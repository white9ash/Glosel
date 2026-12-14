use super::*;

// 每次调用都要求出现一次真实回环请求。缓存误命中会使监听器超时。
async fn request(listener: &TcpListener, engine: &OpenAi, text: &str, body: &str) -> String {
    let server = async {
        let mut socket = receive(
            listener,
            json!({
                "model":engine.model, "stream":engine.stream, "messages":[
                    {"role":"system","content":engine.prompt},{"role":"user","content":text}
                ]
            }),
        )
        .await;
        let kind = if engine.stream {
            "text/event-stream"
        } else {
            "application/json"
        };
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(wire.as_bytes()).await.unwrap();
    };
    let mut output = String::new();
    let (result, ()) = timeout(LIMIT, async {
        tokio::join!(engine.translate(text, |s| output.push_str(s)), server)
    })
    .await
    .unwrap();
    assert_eq!(result, Ok(None));
    output
}

async fn hit(listener: &TcpListener, engine: &OpenAi, text: &str, expected: &str) {
    let mut parts = vec![];
    let result = timeout(LIMIT, engine.translate(text, |s| parts.push(s.to_owned())))
        .await
        .unwrap();
    assert_eq!(result, Ok(None));
    assert_eq!(parts, [expected]);
    assert!(
        timeout(Duration::from_millis(20), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn b13_complete_results_are_shared_only_within_one_configuration() {
    let (first, config) = fixture(true).await;
    let (second, _) = fixture(false).await;
    let engine = OpenAi::new(service(&config), "fixture").unwrap();
    assert_eq!(request(&first, &engine, INPUT, &events()).await, ANSWER);
    hit(&first, &engine.clone(), INPUT, ANSWER).await;
    let other = "Hello! Keep going.";
    assert_eq!(
        request(&first, &engine, other, &format!("{PART}{DONE}")).await,
        "你好"
    );
    hit(&first, &engine, INPUT, ANSWER).await;

    let saved = config.encode().unwrap();
    for (listener, changed) in [
        (&first, saved.replace("example", "new-model")),
        (&first, saved.replace("PRIVATE\"", "翻译为日语\"")),
        (&first, saved.replace("test", "another")),
        (&first, saved.replace("stream = true", "stream = false")),
        (
            &second,
            saved.replace(
                &first.local_addr().unwrap().to_string(),
                &second.local_addr().unwrap().to_string(),
            ),
        ),
    ] {
        let next = Config::parse(&changed).unwrap();
        assert!(next != config);
        let fresh = OpenAi::new(service(&next), "fixture").unwrap();
        let stream = format!("{PART}{DONE}");
        let (body, expected) = if fresh.stream {
            (stream.as_str(), "你好")
        } else {
            (SUCCESS, "按自己的节奏阅读。")
        };
        assert_eq!(request(listener, &fresh, INPUT, body).await, expected);
        hit(listener, &fresh.clone(), INPUT, expected).await;
    }
    hit(&first, &engine, INPUT, ANSWER).await;
}

#[tokio::test]
async fn b13_cache_evicts_least_recent_and_never_stores_an_oversized_prefix() {
    let (listener, config) = fixture(true).await;
    let engine = OpenAi::new(service(&config), "fixture").unwrap();
    let body = format!("{PART}{DONE}");
    for i in 0..32 {
        request(&listener, &engine, &i.to_string(), &body).await;
    }
    hit(&listener, &engine, "0", "你好").await;
    request(&listener, &engine, "32", &body).await;
    hit(&listener, &engine, "0", "你好").await;
    request(&listener, &engine, "1", &body).await;

    let large = "a".repeat(MAX_ENTRY);
    let wire = format!("{PART}{}{DONE}", PART.replace("你好", &large));
    let result = request(&listener, &engine, INPUT, &wire).await;
    assert_eq!(result.len(), "你好".len() + large.len());
    assert_eq!(request(&listener, &engine, INPUT, &body).await, "你好");
    hit(&listener, &engine, INPUT, "你好").await;
}
