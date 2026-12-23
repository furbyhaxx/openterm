use super::*;
use tokio::sync::mpsc;
use tokio::time::{Duration, timeout};

async fn shell(script: &str) -> (Sender<SshCommand>, Receiver<SshEvent>) {
    let (commands, rx) = mpsc::channel(8);
    let (tx, mut events) = mpsc::channel(8);
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    tokio::spawn(run(command, LocalShellSpec::default(), rx, tx));
    std::assert_matches!(next(&mut events).await, SshEvent::Connected { .. });
    (commands, events)
}

async fn next(events: &mut Receiver<SshEvent>) -> SshEvent {
    timeout(Duration::from_secs(3), events.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn interactive_resize_and_final_output() {
    let (commands, mut events) =
        shell("read line; echo got:$line:$TERM:$COLORTERM:$TERM_PROGRAM; stty size; exit 17").await;
    commands
        .send(SshCommand::Resize {
            cols: 112,
            rows: 41,
        })
        .await
        .unwrap();
    commands
        .send(SshCommand::Input(b"hello\n".to_vec()))
        .await
        .unwrap();
    let mut output = Vec::new();
    loop {
        match next(&mut events).await {
            SshEvent::Data(bytes) => output.extend(bytes),
            SshEvent::Closed {
                reason,
                user_initiated: false,
            } => {
                assert_eq!(reason, "exit 17");
                break;
            }
            event => panic!("unexpected event {event:?}"),
        }
    }
    let text = String::from_utf8(output).unwrap();
    assert!(
        text.contains("got:hello:xterm-256color:truecolor:OpenTerm"),
        "{text}"
    );
    assert!(text.contains("41 112"), "{text}");
}

#[tokio::test]
async fn close_reaps_shell_even_when_it_ignores_hangup() {
    let (commands, mut events) = shell("trap '' HUP; echo $$; read line").await;
    let mut bytes = Vec::new();
    while !bytes.contains(&b'\n') {
        let SshEvent::Data(data) = next(&mut events).await else {
            panic!("missing shell pid")
        };
        bytes.extend(data);
    }
    let pid: u32 = String::from_utf8(bytes).unwrap().trim().parse().unwrap();
    commands.send(SshCommand::Close).await.unwrap();
    std::assert_matches!(
        next(&mut events).await,
        SshEvent::Closed {
            user_initiated: true,
            ..
        }
    );
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}
