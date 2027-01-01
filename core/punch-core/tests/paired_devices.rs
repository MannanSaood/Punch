//! Devices that know each other: pairing, what each may do on the other, and
//! that taking it away works at once.
//!
//! Like `rendezvous.rs`, this also runs against the real server when
//! PUNCH_TEST_SERVER is set.

mod common;
use common::{log, setup, switchboard};
use punch_core::devices::pair::{self, PairingHost};
use punch_core::devices::reach::{self, CallError, Caller, Incoming, Reachable, Shares};
use punch_core::devices::shell::{self, ApprovedBy, Availability};
use punch_core::devices::terminal::{End, TerminalInput};
use punch_core::devices::{Devices, Permission};
use punch_core::rendezvous::RendezvousError;
use punch_core::transfer::{OnConflict, Source};
use punch_core::{ForwardProtocol, OperationContext, SessionEvent};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), future)
        .await
        .expect("timed out")
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("punch-devices-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    async fn device(&self, name: &str) -> Devices {
        let devices = Devices::open_in(self.0.join(name)).await.unwrap();
        devices.set_name(name).await.unwrap();
        devices
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Both people see the same words and say yes.
async fn pair(url: &str, host: &Devices, guest: &Devices) {
    let context = OperationContext::default();
    let hosting = PairingHost::open(url, host.clone(), None, context.clone())
        .await
        .unwrap();
    let code = hosting.code().reveal().to_string();
    let (one, other) = tokio::join!(
        hosting.wait(),
        pair::join(url, &code, guest.clone(), None, context)
    );
    let (one, other) = (one.unwrap(), other.unwrap());
    assert_eq!(one.words(), other.words());
    let (one, other) = tokio::join!(one.approve(), other.approve());
    one.unwrap();
    other.unwrap();
}

/// A computer that can be called, and a phone that calls it.
struct Pair {
    computer: Devices,
    phone: Devices,
    /// The phone, as the computer knows it.
    id: String,
    shares: Shares,
    questions: mpsc::Receiver<Incoming>,
    _reachable: Reachable,
    caller: Caller,
    folder: Folder,
    url: String,
}

async fn paired() -> Pair {
    setup();
    let url = switchboard().await;
    let folder = Folder::new();
    let computer = folder.device("computer").await;
    let phone = folder.device("phone").await;
    pair(&url, &computer, &phone).await;
    let shares = Shares::default();
    let (reachable, questions) = Reachable::start(
        &url,
        computer.clone(),
        shares.clone(),
        OperationContext::default(),
    );
    let mut online = reachable.online();
    online.wait_for(|online| *online).await.unwrap();
    Pair {
        id: computer.find("phone").unwrap().id,
        caller: Caller {
            server: url.clone(),
            devices: phone.clone(),
            context: OperationContext::default(),
        },
        computer,
        phone,
        shares,
        questions,
        _reachable: reachable,
        folder,
        url,
    }
}

impl Pair {
    async fn source(&self, name: &str, content: &[u8]) -> Source {
        let path = self.folder.0.join(name);
        std::fs::write(&path, content).unwrap();
        Source::open(&path).await.unwrap()
    }

    async fn allow(&self, permission: Permission) {
        self.computer.allow(&self.id, permission).await.unwrap();
    }

    async fn send(&self, name: &str, content: &[u8]) -> anyhow::Result<()> {
        let source = self.source(name, content).await;
        self.caller.send_files("computer", vec![source]).await
    }

    fn chat(&self) -> Talk {
        let (keyboard, input) = tokio::io::duplex(4096);
        let (output, screen) = tokio::io::duplex(4096);
        let caller = self.caller.clone();
        Talk {
            keyboard,
            screen,
            task: tokio::spawn(async move {
                let input = BufReader::new(input);
                caller
                    .chat("computer", false, input, output)
                    .await
                    .map(drop)
            }),
        }
    }
}

struct Talk {
    keyboard: tokio::io::DuplexStream,
    screen: tokio::io::DuplexStream,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
}

fn is(result: anyhow::Result<impl Sized>, expected: CallError) {
    let error = result.map(drop).expect_err("it should have failed");
    assert_eq!(
        error.downcast_ref::<CallError>(),
        Some(&expected),
        "{error:#}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_may_do_nothing() {
    within(async {
        let pair = paired().await;
        assert!(pair.computer.list().unwrap()[0].permissions.is_empty());
        assert_eq!(pair.phone.list().unwrap()[0].name, "computer");
        let online = reach::online(&pair.url, &pair.phone).await.unwrap();
        assert_eq!(online, [pair.phone.list().unwrap()[0].id.clone()]);
        assert_eq!(
            reach::online(&pair.url, &pair.computer)
                .await
                .unwrap()
                .len(),
            0
        );

        let view = pair.caller.look("COMPUTER").await.unwrap();
        assert!(view.permissions.is_empty() && view.ports.is_empty());
        let id = &pair.computer.list().unwrap()[0];
        pair.shares.add(id, 9, ForwardProtocol::Tcp, "").unwrap();
        is(pair.send("a.txt", b"a").await, CallError::NotAllowed);
        is(pair.chat().task.await.unwrap(), CallError::NotAllowed);
        is(
            pair.caller.use_port("computer", 9, None).await,
            CallError::NotAllowed,
        );
        is(
            pair.caller.terminal("computer", 80, 24, None).await,
            CallError::NotAllowed,
        );
        // Being allowed to ask for a terminal is not enough either.
        pair.allow(Permission::Terminal).await;
        is(
            pair.caller.terminal("computer", 80, 24, None).await,
            CallError::NotAllowed,
        );
        assert!(pair.caller.look("nobody").await.is_err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_needs_both_people() {
    setup();
    let url = switchboard().await;
    let folder = Folder::new();
    let (one, other) = (folder.device("one").await, folder.device("other").await);
    within(async {
        for approves in [false, true] {
            let context = OperationContext::default();
            let hosting = PairingHost::open(&url, one.clone(), None, context.clone())
                .await
                .unwrap();
            let code = hosting.code().reveal().to_string();
            let (host, guest) = tokio::join!(
                hosting.wait(),
                pair::join(&url, &code, other.clone(), None, context)
            );
            let (host, guest) = (host.unwrap(), guest.unwrap());
            assert_eq!((host.name(), guest.name()), ("other", "one"));
            assert!(host.replaces().is_none());
            let host = tokio::spawn(host.approve());
            if approves {
                // It vanishes instead of saying anything.
                drop(guest);
            } else {
                guest.reject().await;
            }
            assert!(host.await.unwrap().is_err());
            assert!(one.list().unwrap().is_empty() && other.list().unwrap().is_empty());
        }

        // A wrong guess uses the code up, and nobody can pair with themselves.
        let context = OperationContext::default();
        let hosting = PairingHost::open(&url, one.clone(), None, context.clone())
            .await
            .unwrap();
        let code = hosting.code().reveal().to_string();
        let (host, guest) = tokio::join!(
            hosting.wait(),
            pair::join(&url, &code, one.clone(), None, context)
        );
        assert!(host.is_err() && guest.is_err());
        assert!(one.list().unwrap().is_empty());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_again_starts_from_nothing() {
    within(async {
        let pair = paired().await;
        pair.allow(Permission::Files).await;
        self::pair(&pair.url, &pair.computer, &pair.phone).await;
        let list = pair.computer.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_ne!(list[0].id, pair.id);
        assert!(list[0].permissions.is_empty());
        // And the new link works.
        loop {
            match pair.caller.look("computer").await {
                Ok(_) => break,
                Err(error) => assert!(error.downcast_ref::<CallError>().is_some(), "{error:#}"),
            }
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_can_get_another_name_here() {
    within(async {
        let pair = paired().await;
        let computer = &pair.computer;
        // Folders may not differ only in capitals everywhere.
        let other = pair.folder.device("other").await;
        other.set_name("Phone").await.unwrap();
        self::pair(&pair.url, computer, &other).await;
        let second = computer.find("Phone 2").unwrap();
        assert_eq!(second.called_itself.as_deref(), Some("Phone"));

        pair.allow(Permission::Files).await;
        let renamed = computer.rename(&pair.id, " My  phone ").await.unwrap();
        assert_eq!(renamed.name, "My phone");
        assert_eq!(renamed.called_itself.as_deref(), Some("phone"));
        // It is still the same one, and may do what it could do before.
        assert_eq!(computer.find("my phone").unwrap().id, pair.id);
        assert_eq!(renamed.permissions, [Permission::Files]);
        assert!(computer.find("phone").is_err());
        // Nobody can be taken for somebody else.
        for taken in ["my PHONE", "", "a\u{202e}b"] {
            assert!(computer.rename(&second.id, taken).await.is_err());
        }
        // The phone keeps its own name, and the one here outlasts a new pairing.
        assert_eq!(pair.phone.settings().unwrap().name, "phone");
        self::pair(&pair.url, computer, &pair.phone).await;
        let again = computer.find("My phone").unwrap();
        assert_ne!(again.id, pair.id);
        assert!(again.permissions.is_empty());
        let back = computer.rename(&again.id, "phone").await.unwrap();
        assert_eq!(back.called_itself, None);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_go_where_the_person_says() {
    within(async {
        let mut pair = paired().await;
        pair.allow(Permission::Files).await;
        let sources = vec![
            pair.source("one.txt", b"first").await,
            pair.source("two.txt", &[7; 100_000]).await,
            pair.source("three.txt", b"").await,
        ];
        let caller = pair.caller.clone();
        let sending = tokio::spawn(async move { caller.send_files("computer", sources).await });
        let Some(Incoming::Files(request)) = pair.questions.recv().await else {
            panic!("not a file request")
        };
        assert_eq!(request.device().name, "phone");
        assert_eq!(request.files().len(), 3);
        let target = pair.folder.0.join("received");
        let context = OperationContext::default();
        let saved = request
            .accept(&target, &[1, 2], OnConflict::Refuse, &context)
            .await
            .unwrap();
        assert_eq!(saved, [target.join("two.txt"), target.join("three.txt")]);
        assert_eq!(std::fs::read(&saved[0]).unwrap(), [7; 100_000]);
        assert!(!target.join("one.txt").exists());
        sending.await.unwrap().unwrap();

        // No is an answer as well, and so is not answering at all. After a no the
        // device may not ask again for a while, so that comes last.
        for silent in [true, false] {
            let source = pair.source("no.txt", b"no").await;
            let caller = pair.caller.clone();
            let sending =
                tokio::spawn(async move { caller.send_files("computer", vec![source]).await });
            let Some(Incoming::Files(request)) = pair.questions.recv().await else {
                panic!("not a file request")
            };
            if silent {
                drop(request);
            } else {
                request.decline().await.unwrap();
            }
            is(sending.await.unwrap(), CallError::Declined);
        }
        let entries = log("transfers.json");
        let of_phone: Vec<_> = entries
            .iter()
            .filter(|it| it["device"] == "phone" && it["filename"] != "a.txt")
            .collect();
        assert_eq!(of_phone.len(), 4, "{entries:?}");
        assert_eq!(of_phone[0]["decision"], "rejected");
        assert_eq!(of_phone[1]["decision"], "accepted");
    })
    .await;
}

/// Both wait for the direct path only after they agreed.
#[tokio::test(flavor = "multi_thread")]
async fn direct_only_works_between_paired_devices() {
    within(async {
        let mut pair = paired().await;
        pair.allow(Permission::Files).await;
        pair.caller.context = OperationContext::default().with_direct_only(true);
        let view = pair.caller.look("computer").await.unwrap();
        assert_eq!(view.permissions, [Permission::Files]);
        let source = pair.source("a.txt", b"direct").await;
        let caller = pair.caller.clone();
        let sending =
            tokio::spawn(async move { caller.send_files("computer", vec![source]).await });
        let Some(Incoming::Files(request)) = pair.questions.recv().await else {
            panic!("not a file request")
        };
        let target = pair.folder.0.join("received");
        let context = OperationContext::default();
        let saved = request
            .accept(&target, &[0], OnConflict::Refuse, &context)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&saved[0]).unwrap(), b"direct");
        sending.await.unwrap().unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn names_differ_in_something_that_can_be_seen() {
    setup();
    let folder = Folder::new();
    let devices = folder.device("one").await;
    for (name, kept) in [
        (" My\u{a0} phone ", "My phone"),
        ("My\u{3000}phone", "My phone"),
        ("\u{2764}\u{fe0f} phone", "\u{2764} phone"),
    ] {
        devices.set_name(name).await.unwrap();
        assert_eq!(devices.settings().unwrap().name, kept);
    }
    for name in ["", " \u{a0}", "a\u{200b}b", "a\u{202e}b", "a\nb\u{1b}"] {
        assert!(devices.set_name(name).await.is_err(), "{name:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_question_at_a_time_and_only_while_somebody_waits() {
    within(async {
        let mut pair = paired().await;
        pair.allow(Permission::Chat).await;
        let first = pair.chat();
        let Some(Incoming::Chat(request)) = pair.questions.recv().await else {
            panic!("not a chat")
        };
        is(pair.chat().task.await.unwrap(), CallError::Busy);
        // The caller gives up, which the person asked has to see.
        first.task.abort();
        request.gone().await;
        let (input, output) = (tokio::io::empty(), tokio::io::sink());
        let context = OperationContext::default();
        assert!(request
            .accept(false, input, output, &context)
            .await
            .is_err());

        // Giving up is not being refused: it may ask again at once.
        let given_up = pair.chat();
        let Some(Incoming::Chat(request)) = pair.questions.recv().await else {
            panic!("not a chat")
        };
        given_up.task.abort();
        request.gone().await;
        request.decline().await;

        // Taking the permission away withdraws the question.
        let second = pair.chat();
        let Some(Incoming::Chat(request)) = pair.questions.recv().await else {
            panic!("not a chat")
        };
        pair.computer
            .deny(&pair.id, Permission::Chat)
            .await
            .unwrap();
        pair.allow(Permission::Chat).await;
        request.gone().await;
        let (input, output) = (tokio::io::empty(), tokio::io::sink());
        assert!(request
            .accept(false, input, output, &context)
            .await
            .is_err());
        is(second.task.await.unwrap(), CallError::Declined);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_device_ends_what_it_is_doing() {
    within(async {
        for by_computer in [true, false] {
            let mut pair = paired().await;
            pair.allow(Permission::Chat).await;
            let mut talk = pair.chat();
            let Some(Incoming::Chat(request)) = pair.questions.recv().await else {
                panic!("not a chat")
            };
            let (_keyboard, input) = tokio::io::duplex(4096);
            let (output, mut screen) = tokio::io::duplex(4096);
            let hosting = tokio::spawn(async move {
                let context = OperationContext::default();
                request
                    .accept(true, BufReader::new(input), output, &context)
                    .await
            });
            talk.keyboard.write_all(b"hello\n").await.unwrap();
            let mut seen = [0; 8];
            screen.read_exact(&mut seen).await.unwrap();
            assert_eq!(&seen, b"< hello\n");

            let began = std::time::Instant::now();
            let removed = if by_computer {
                pair.computer.remove(&pair.id).await
            } else {
                pair.phone
                    .remove(&pair.phone.find("computer").unwrap().id)
                    .await
            };
            removed.unwrap();
            let (host, guest) = (hosting.await.unwrap(), talk.task.await.unwrap());
            assert!(began.elapsed() < Duration::from_secs(5));
            if by_computer {
                is(host, CallError::Removed);
                assert!(guest.is_err());
                // It is gone for good, and learns no more than that.
                is(pair.caller.look("computer").await, CallError::NotReachable);
            } else {
                is(guest, CallError::Removed);
                assert!(pair.caller.look("computer").await.is_err());
            }
            drop(talk.screen);
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_is_shared_with_one_device_until_it_is_not() {
    within(async {
        let pair = paired().await;
        pair.allow(Permission::Ports).await;
        let service = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = service.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut tcp, _) = service.accept().await.unwrap();
                tokio::spawn(async move {
                    let (mut read, mut write) = tcp.split();
                    let _ = tokio::io::copy(&mut read, &mut write).await;
                });
            }
        });
        is(
            pair.caller.use_port("computer", port, None).await,
            CallError::NotAllowed,
        );
        let phone = pair.computer.find("phone").unwrap();
        let share = pair
            .shares
            .add(&phone, port, ForwardProtocol::Tcp, "Echo")
            .unwrap();
        assert!(pair
            .shares
            .add(&phone, port, ForwardProtocol::Tcp, "")
            .is_err());
        let view = pair.caller.look("computer").await.unwrap();
        assert_eq!(view.permissions, [Permission::Ports]);
        assert_eq!(
            (view.ports[0].port, view.ports[0].name.as_str()),
            (port, "Echo")
        );

        let mut events = pair.caller.context.subscribe();
        let caller = pair.caller.clone();
        let using = tokio::spawn(async move { caller.use_port("computer", port, None).await });
        let local = loop {
            if let SessionEvent::ForwardReady { local_port, .. } = events.recv().await.unwrap() {
                break local_port;
            }
        };
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", local))
            .await
            .unwrap();
        tcp.write_all(b"ping").await.unwrap();
        let mut answer = [0; 4];
        tcp.read_exact(&mut answer).await.unwrap();
        assert_eq!(&answer, b"ping");
        pair.shares.remove(&share.id);
        assert!(using.await.unwrap().is_err());
        assert!(!matches!(tcp.read(&mut answer).await, Ok(1..)));
        is(
            pair.caller.use_port("computer", port, None).await,
            CallError::NotAllowed,
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_or_old_list_lets_nobody_in() {
    within(async {
        let pair = paired().await;
        let path = pair.folder.0.join("computer").join("devices.punch");
        let old = std::fs::read(&path).unwrap();
        pair.computer.remove(&pair.id).await.unwrap();
        let new = std::fs::read(&path).unwrap();

        // Bringing back the old list would bring back the phone.
        std::fs::write(&path, &old).unwrap();
        while pair.computer.list().is_ok() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let folder = pair.folder.0.join("computer");
        assert!(Devices::open_in(folder.clone()).await.is_err());
        assert!(pair
            .computer
            .allow(&pair.id, Permission::Files)
            .await
            .is_err());

        let mut changed = new.clone();
        *changed.last_mut().unwrap() ^= 1;
        for damaged in [&changed[..], &new[..10], &[]] {
            std::fs::write(&path, damaged).unwrap();
            assert!(Devices::open_in(folder.clone()).await.is_err());
        }
        std::fs::write(&path, &new).unwrap();
        while pair.computer.list().is_err() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(pair.computer.list().unwrap().is_empty());
        assert!(Devices::open_in(folder).await.is_ok());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_program_can_lock_a_device_out() {
    within(async {
        let mut pair = paired().await;
        pair.allow(Permission::Files).await;
        pair.caller.look("computer").await.unwrap();
        let folder = pair.folder.0.join("computer");
        let other_program = Devices::open_in(folder).await.unwrap();

        // What was asked before does not outlast it, whatever the answer is.
        let source = pair.source("a.txt", b"hello").await;
        let caller = pair.caller.clone();
        let sending =
            tokio::spawn(async move { caller.send_files("computer", vec![source]).await });
        let Some(Incoming::Files(request)) = pair.questions.recv().await else {
            panic!("not files")
        };
        other_program.remove(&pair.id).await.unwrap();
        // Not a second later: this one has not looked at the list again yet.
        let target = pair.folder.0.join("target");
        let accepted = request
            .accept(
                &target,
                &[0],
                OnConflict::KeepBoth,
                &OperationContext::default(),
            )
            .await;
        assert!(accepted.is_err());
        assert!(!target.join("a.txt").exists());
        assert!(sending.await.unwrap().is_err());

        // The same for a new call.
        let error = pair.caller.look("computer").await.map(drop).unwrap_err();
        assert!(
            matches!(
                error.downcast_ref(),
                Some(CallError::NotReachable | CallError::NotAllowed)
            ),
            "{error:#}"
        );
        assert!(pair.questions.try_recv().is_err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_pairing_code_leads_nowhere() {
    setup();
    let url = switchboard().await;
    let folder = Folder::new();
    let (one, other) = (folder.device("one").await, folder.device("other").await);
    within(async {
        let context = OperationContext::default();
        let hosting = PairingHost::open(&url, one.clone(), None, context.clone())
            .await
            .unwrap();
        let slot = hosting.code().reveal()[..4].to_string();
        let waiting = tokio::spawn(hosting.wait());
        let error = pair::join(&url, &format!("{slot}-222-222"), other, None, context)
            .await
            .map(drop)
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref(), Some(RendezvousError::WrongCode)),
            "{error:#}"
        );
        waiting.abort();
        assert!(one.list().unwrap().is_empty());
    })
    .await;
}

/// All of it in one test, because a computer has only one place for a terminal.
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_needs_a_yes_and_ends_at_once_when_told_to() {
    within(async {
        let mut pair = paired().await;
        pair.allow(Permission::Terminal).await;
        pair.computer.set_hosting(true).await.unwrap();
        if shell::availability().unwrap() == Availability::No {
            // This is what an administrator gets, whatever is switched on.
            let asked = pair.caller.terminal("computer", 80, 24, None).await;
            return is(asked, CallError::NotAllowed);
        }

        for stop in ["exit", "remove a permission", "stop all"] {
            let caller = pair.caller.clone();
            let asking =
                tokio::spawn(async move { caller.terminal("computer", 200, 50, None).await });
            let Some(Incoming::Terminal(request)) = pair.questions.recv().await else {
                panic!("not a terminal")
            };
            assert!(!asking.is_finished());
            assert!(!request.is_unlocked());
            let hosting = tokio::spawn(async move {
                let context = OperationContext::default();
                request.accept(&context).await
            });
            let terminal = asking.await.unwrap().unwrap();
            is(
                pair.caller.terminal("computer", 80, 24, None).await,
                CallError::Busy,
            );
            let (keys, input) = mpsc::channel(8);
            let (output, mut screen) = tokio::io::duplex(1024 * 1024);
            let using = tokio::spawn(terminal.run(input, output));
            // What is typed is echoed, so the answer has to look different.
            let typed = "echo punch$(1+1)works\r";
            let typed = if cfg!(windows) {
                typed.to_string()
            } else {
                typed.replace("$(1+1)", "$((1+1))")
            };
            keys.send(TerminalInput::Keys(typed.into())).await.unwrap();
            let mut seen = String::new();
            let mut buffer = [0; 4096];
            while !seen.contains("punch2works") {
                let count = screen.read(&mut buffer).await.unwrap();
                assert_ne!(count, 0, "{seen}");
                seen.push_str(&String::from_utf8_lossy(&buffer[..count]));
            }
            let began = std::time::Instant::now();
            let expected = match stop {
                "exit" => {
                    keys.send(TerminalInput::Keys("exit\r".into()))
                        .await
                        .unwrap();
                    End::Exited
                }
                "stop all" => {
                    pair.computer.stop_terminals().await.unwrap();
                    End::Stopped
                }
                _ => {
                    pair.computer
                        .deny(&pair.id, Permission::Terminal)
                        .await
                        .unwrap();
                    End::Revoked
                }
            };
            assert_eq!(using.await.unwrap().unwrap(), expected, "{stop}");
            assert_eq!(hosting.await.unwrap().unwrap(), expected);
            assert!(began.elapsed() < Duration::from_secs(6), "{stop}");
            pair.allow(Permission::Terminal).await;
        }

        let records = shell::history().await.unwrap();
        assert_eq!(records.len(), 6);
        assert!(records
            .iter()
            .all(|it| it.approved_by == ApprovedBy::Person));
        assert_eq!(records[1].ended, Some(End::Exited));
        let kept = std::fs::read_to_string(setup().join("logs").join("terminal.json")).unwrap();
        assert!(!kept.contains("works"));

        // Without anybody here, once that was allowed.
        let hour = Duration::from_secs(3600);
        pair.computer
            .allow_unattended(&pair.id, hour)
            .await
            .unwrap();
        assert!(pair
            .computer
            .allow_unattended(&pair.id, hour * 25)
            .await
            .is_err());
        let terminal = pair
            .caller
            .terminal("computer", 80, 24, None)
            .await
            .unwrap();
        let (keys, input) = mpsc::channel(8);
        let using = tokio::spawn(terminal.run(input, tokio::io::sink()));
        tokio::time::sleep(Duration::from_millis(300)).await;
        pair.computer.deny_unattended(&pair.id).await.unwrap();
        assert_eq!(using.await.unwrap().unwrap(), End::Revoked);
        drop(keys);
        // The place is free again once the end is in the log.
        while shell::history().await.unwrap().len() < 8 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;

        // Refused once, it has to wait before it may ask again.
        let caller = pair.caller.clone();
        let asking = tokio::spawn(async move { caller.terminal("computer", 80, 24, None).await });
        let Some(Incoming::Terminal(request)) = pair.questions.recv().await else {
            panic!("not a terminal")
        };
        request.decline().await;
        is(asking.await.unwrap(), CallError::Declined);
        is(
            pair.caller.terminal("computer", 80, 24, None).await,
            CallError::Busy,
        );
    })
    .await;
}

/// One field for every kind of code: the other device says what it is for.
#[tokio::test(flavor = "multi_thread")]
async fn a_code_says_what_it_is_for() {
    use punch_core::opened::{self, Opened};
    setup();
    let url = switchboard().await;
    let folder = Folder::new();
    let devices = folder.device("one").await;
    let path = folder.0.join("a.txt");
    std::fs::write(&path, b"hello").unwrap();
    within(async {
        let context = OperationContext::default;
        let open = |code: String| {
            let url = url.clone();
            async move { opened::open(&url, &code, context()).await }
        };

        let sender = punch_core::transfer::FileSender::open(&url, &path, context())
            .await
            .unwrap();
        let code = sender.code().reveal().to_string();
        let sending = tokio::spawn(sender.send(1));
        let Opened::Files(files) = open(code).await.unwrap() else {
            panic!("not files")
        };
        assert_eq!(files.files()[0].filename, "a.txt");
        let saved = files.accept(&folder.0.join("one")).await.unwrap();
        assert_eq!(std::fs::read(&saved[0]).unwrap(), b"hello");
        sending.await.unwrap().unwrap();

        let host =
            punch_core::forward::ForwardHost::open(&url, 8080, ForwardProtocol::Tcp, 1, context())
                .await
                .unwrap();
        let code = host.code().reveal().to_string();
        let hosting = tokio::spawn(host.run());
        let Opened::Port(port) = open(code).await.unwrap() else {
            panic!("not a port")
        };
        assert_eq!(port.offer().port, 8080);
        port.decline().await.unwrap();
        let _ = hosting.await.unwrap();

        let host = PairingHost::open(&url, devices, None, context())
            .await
            .unwrap();
        let code = host.code().reveal().to_string();
        let waiting = tokio::spawn(host.wait());
        let opened = open(code).await.unwrap();
        assert!(matches!(opened, Opened::Pairing(_)), "{opened:?}");
        // Nothing about this device was told by looking.
        drop(opened);
        waiting.abort();
    })
    .await;
}
