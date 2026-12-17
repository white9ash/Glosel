use super::*;

#[test]
fn b15_literal_search_order_and_refresh_follow_the_same_snapshot() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    assert!(
        search(&mut db, "", None, Order::Newest, 0)
            .unwrap()
            .items
            .is_empty()
    );
    for (text, meaning, time) in [
        ("Bilingual", "双语的 100%", 2000),
        ("take   into account", "考虑到", 2000),
        ("earlier", "更早", 1000),
    ] {
        add(
            &db,
            &Record {
                kind: if text.contains(' ') {
                    EntryKind::Phrase
                } else {
                    EntryKind::Word
                },
                definition: meaning.into(),
                created_at_ms: time,
                ..word(text)
            },
        )
        .unwrap();
    }
    let mut list = |order| {
        search(&mut db, "", None, order, 0)
            .unwrap()
            .items
            .into_iter()
            .map(|i| i.saved.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(list(Order::Newest), [2, 1, 3]);
    assert_eq!(list(Order::Oldest), [3, 1, 2]);
    for (query, expected) in [
        ("LiNg", 1),
        ("TAKE\t INTO", 2),
        ("考虑", 2),
        ("%", 1),
        ("_", 0),
        ("' OR 1=1", 0),
    ] {
        let page = search(&mut db, query, None, Order::Newest, 0).unwrap();
        assert_eq!(page.count, u64::from(expected != 0));
        if expected != 0 {
            assert_eq!(page.items[0].saved.id, expected);
            assert_eq!(page.items[0].utc, "1970-01-01 00:00:02");
        }
    }
    assert!(remove(&db, 2).unwrap());
    assert_eq!(
        search(&mut db, "考虑", None, Order::Oldest, 0)
            .unwrap()
            .count,
        0
    );
    assert_eq!(
        search(&mut db, "", None, Order::Oldest, 0).unwrap().count,
        2
    );
}

#[test]
fn b15_day_counts_follow_the_filter_and_ignore_sort_direction() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    // 同日用相同时间，异日隔开三天，避免测试依赖机器时区。
    for (text, time) in [
        ("book", 0),
        ("bookmark", 0),
        ("page", 0),
        ("notebook", 259_200_000),
    ] {
        add(
            &db,
            &Record {
                created_at_ms: time,
                ..word(text)
            },
        )
        .unwrap();
    }
    for (order, expected) in [(Order::Oldest, [2, 2, 1]), (Order::Newest, [1, 2, 2])] {
        let page = search(&mut db, "BOOK", None, order, 0).unwrap();
        assert_eq!(page.count, 3);
        assert_eq!(
            page.items.iter().map(|i| i.day_count).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn b15_deleting_last_page_returns_to_the_previous_page() {
    let mut db = Connection::open_in_memory().unwrap();
    migrate(&mut db, MIGRATIONS).unwrap();
    for i in 0..=PAGE_SIZE {
        add(&db, &word(&"a".repeat(i as usize + 1))).unwrap();
    }
    add(
        &db,
        &Record {
            kind: EntryKind::Phrase,
            ..word("take into account")
        },
    )
    .unwrap();
    let phrases = search(&mut db, "中文", Some(EntryKind::Phrase), Order::Newest, 1).unwrap();
    assert_eq!(
        (phrases.count, phrases.index, phrases.items.len()),
        (1, 0, 1)
    );
    assert_eq!(phrases.items[0].saved.record.original, "take into account");
    assert_eq!(phrases.items[0].day_count, 1);
    let last = search(&mut db, "", Some(EntryKind::Word), Order::Newest, u64::MAX).unwrap();
    assert_eq!(last.index, 1);
    assert_eq!(last.items.len(), 1);
    assert_eq!(last.items[0].saved.id, 1);
    assert_eq!(last.items[0].day_count, PAGE_SIZE + 1);
    assert!(remove(&db, 1).unwrap());
    let page = search(&mut db, "", Some(EntryKind::Word), Order::Newest, 1).unwrap();
    assert_eq!(page.index, 0);
    assert_eq!(page.items.len() as u64, PAGE_SIZE);
    assert_eq!(page.items[0].day_count, PAGE_SIZE);
}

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
