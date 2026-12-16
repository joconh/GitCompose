use git_compose_adapters::telegram::Telegram;
use git_compose_application::ports::Notifier;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn posts_a_marked_message_to_the_bot_api() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        while !String::from_utf8_lossy(&request).ends_with('}') {
            let read = socket.read(&mut buffer).await.unwrap();
            request.extend_from_slice(&buffer[..read]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        String::from_utf8(request).unwrap()
    });

    Telegram::new(Some("TOKEN".into()), Some("42".into()), base)
        .failure("broke")
        .await;

    let request = server.await.unwrap();
    assert!(
        request.starts_with("POST /botTOKEN/sendMessage"),
        "{request}"
    );
    assert!(request.contains(r#""chat_id":"42""#));
    assert!(request.contains("❌ **GitOps Agent**\\n\\nbroke"));
}

#[tokio::test]
async fn does_nothing_without_credentials() {
    // An unroutable base would hang or fail if a request were attempted.
    Telegram::new(None, None, "http://invalid.invalid".into())
        .success("ignored")
        .await;
}
