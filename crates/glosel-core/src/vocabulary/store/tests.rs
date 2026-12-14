use super::*;

fn word(text: &str) -> Record {
    Record {
        kind: EntryKind::Word,
        original: text.into(),
        definition: "中文, \"释义\"\n第二行".into(),
        source: Source::User,
        created_at_ms: 10,
    }
}

#[test]
fn b14_migration_rolls_back_schema_version_and_data() {
    let mut db = Connection::open_in_memory().unwrap();
    let broken = [
        MIGRATIONS[0],
        "ALTER TABLE favorites ADD COLUMN note TEXT;
         DELETE FROM favorites;
         INSERT INTO missing VALUES(1);",
    ];
    assert_eq!(migrate(&mut db, &broken), Err(Error::Storage));
    assert_eq!(version(&db).unwrap(), 0);
    migrate(&mut db, MIGRATIONS).unwrap();
    let original = word("bilingual");
    assert!(add(&db, &original).unwrap());
    assert_eq!(migrate(&mut db, &broken), Err(Error::Storage));
    assert_eq!(version(&db).unwrap(), 1);
    assert!(db.prepare("SELECT note FROM favorites").is_err());
    assert!(
        get(&db, EntryKind::Word, "BILINGUAL")
            .unwrap()
            .unwrap()
            .record
            == original
    );

    let next = [MIGRATIONS[0], "ALTER TABLE favorites ADD COLUMN note TEXT;"];
    migrate(&mut db, &next).unwrap();
    migrate(&mut db, &next).unwrap();
    assert_eq!(version(&db).unwrap(), 2);
    assert_eq!(migrate(&mut db, MIGRATIONS), Err(Error::Incompatible));
    assert_eq!(status(&mut db).unwrap().count, 1);
}

#[test]
fn incompatible_databases_are_not_adopted_or_reset() {
    for sql in [
        "CREATE TABLE entries(word TEXT)",
        "PRAGMA application_id=123",
        "PRAGMA user_version=1",
        "PRAGMA application_id=0x474C5642; PRAGMA user_version=1; CREATE TABLE favorites(id INTEGER)",
    ] {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(sql).unwrap();
        assert_eq!(migrate(&mut db, MIGRATIONS), Err(Error::Incompatible));
        assert!(db.prepare("SELECT normalized FROM favorites").is_err());
    }
}

#[test]
fn b14_import_preserves_first_per_kind_and_counts_rejections() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    let first = word("IceCream");
    let duplicate = Record {
        created_at_ms: 1,
        definition: "覆盖".into(),
        ..word(" ICECREAM ")
    };
    let phrase = Record {
        kind: EntryKind::Phrase,
        ..first.clone()
    };
    let result = import(
        &mut db,
        vec![
            first.clone(),
            word("   "),
            duplicate,
            word("This is a sentence."),
            Record {
                definition: " \t".into(),
                ..word("blank")
            },
            Record {
                definition: "bad\0value".into(),
                ..word("bad")
            },
            Record {
                created_at_ms: -1,
                ..word("ancient")
            },
            Record {
                created_at_ms: 253_402_300_800_000,
                ..word("future")
            },
            word("take into account"),
            phrase.clone(),
        ],
    )
    .unwrap();
    assert_eq!(
        result,
        ImportSummary {
            inserted: 2,
            duplicates: 1,
            invalid: 7
        }
    );
    for expected in [first, phrase] {
        assert!(get(&db, expected.kind, "icecream").unwrap().unwrap().record == expected);
    }
}

#[test]
fn imported_phrase_ignores_indented_line_breaks_without_changing_the_snapshot() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    let first = Record {
        kind: EntryKind::Phrase,
        ..word(" Take\r\n    Into\tAccount ")
    };
    let duplicate = Record {
        kind: EntryKind::Phrase,
        ..word("take into account")
    };
    assert_eq!(
        import(&mut db, vec![first.clone(), duplicate]).unwrap(),
        ImportSummary {
            inserted: 1,
            duplicates: 1,
            invalid: 0
        }
    );
    assert!(
        get(&db, EntryKind::Phrase, "TAKE INTO ACCOUNT")
            .unwrap()
            .unwrap()
            .record
            == first
    );
}

#[test]
fn b14_storage_error_rolls_back_the_entire_batch() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    assert!(add(&db, &word("existing")).unwrap());
    db.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON favorites
        WHEN NEW.original = 'last' BEGIN SELECT RAISE(ABORT, 'private details'); END;",
    )
    .unwrap();
    let err = import(&mut db, vec![word("first"), word(""), word("last")]).unwrap_err();
    assert_eq!(err, Error::Storage);
    assert!(!err.to_string().contains("private"));
    assert_eq!(status(&mut db).unwrap().count, 1);
    assert!(get(&db, EntryKind::Word, "existing").unwrap().is_some());
    assert!(add(&db, &word("first")).unwrap());
}
