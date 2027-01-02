//! What another device could try, over real connections: somebody who learned
//! one secret but not the other, somebody who repeats what they overheard, and
//! somebody who sends nonsense.

use super::pair::{check_proof, prove, Role};
use super::reach::{
    reach, CallError, Caller, Incoming, Opening, Reachable, Reply, Request, Shares, Unlocked,
};
use super::unlock::{testing::Finger, UnlockKey};
use super::{wire, Devices, NewDevice, Permission};
use crate::OperationContext;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

#[path = "../../../tests/common/mod.rs"]
mod common;

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), future)
        .await
        .expect("timed out")
}

struct Scene {
    folder: std::path::PathBuf,
    url: String,
    computer: Devices,
    questions: mpsc::Receiver<Incoming>,
    _reachable: Reachable,
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

const LINK: [u8; 32] = [7; 32];
/// A computer offers one terminal at a time, and the tests are one computer.
static TERMINAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn entry(name: &str, of: &Devices, unlock: Option<Vec<u8>>) -> NewDevice {
    NewDevice {
        name: name.into(),
        platform: "test".into(),
        key: *of.public_key().as_bytes(),
        link: Zeroizing::new(LINK),
        unlock,
    }
}

impl Scene {
    /// A computer that knows a phone, which may do everything there.
    async fn new(unlock: Option<Vec<u8>>) -> (Self, Caller) {
        common::setup();
        let folder = std::env::temp_dir().join(format!("punch-attack-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let url = common::switchboard().await;
        let computer = Devices::open_in(folder.join("computer")).await.unwrap();
        let phone = Devices::open_in(folder.join("phone")).await.unwrap();
        phone.add(entry("computer", &computer, None)).await.unwrap();
        let known = computer.add(entry("phone", &phone, unlock)).await.unwrap();
        for permission in Permission::ALL {
            computer.allow(&known.id, permission).await.unwrap();
        }
        computer.set_hosting(true).await.unwrap();
        let (reachable, questions) = Reachable::start(
            &url,
            computer.clone(),
            Shares::default(),
            OperationContext::default(),
        );
        let _ = reachable.online().wait_for(|online| *online).await.unwrap();
        let caller = Caller {
            server: url.clone(),
            devices: phone,
            context: OperationContext::default(),
        };
        let scene = Self {
            folder,
            url,
            computer,
            questions,
            _reachable: reachable,
        };
        (scene, caller)
    }
}

/// Get as far as knowing the link key gets anybody.
async fn dial(caller: &Caller) -> (Connection, SendStream, RecvStream, impl Sized) {
    let device = caller.devices.device("computer").unwrap();
    let joined = reach(&caller.server, &device, 5, &caller.context)
        .await
        .unwrap();
    let connection = joined.connect(&caller.context).await.unwrap();
    let (send, mut recv) = connection.accept_bi().await.unwrap();
    let Opening { proof } = wire::recv(&mut recv).await.unwrap();
    let own = caller.devices.public_key();
    check_proof(&proof, &connection, Role::Host, &own, &device.key).unwrap();
    (connection, send, recv, joined)
}

fn proof(caller: &Caller, connection: &Connection) -> String {
    let computer = caller.devices.device("computer").unwrap().key;
    prove(
        caller.devices.identity(),
        connection,
        Role::Guest,
        &computer,
    )
    .unwrap()
}

/// The host hangs up without an answer.
async fn is_thrown_out(recv: &mut RecvStream) {
    assert!(wire::recv::<Reply>(recv).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_link_key_alone_opens_nothing() {
    within(async {
        let (scene, phone) = Scene::new(None).await;
        // Mallory has everything the phone has, except its permanent key.
        let mallory = Devices::open_in(scene.folder.join("mallory"))
            .await
            .unwrap();
        let known = entry("computer", &scene.computer, None);
        mallory.add(known).await.unwrap();
        let mallory = Caller {
            devices: mallory,
            ..phone.clone()
        };
        // The computer proves itself to the phone, not to whoever is there.
        assert!(mallory.look("computer").await.is_err());

        // And ignoring that does not help.
        let device = mallory.devices.device("computer").unwrap();
        let joined = reach(&scene.url, &device, 5, &mallory.context)
            .await
            .unwrap();
        let connection = joined.connect(&mallory.context).await.unwrap();
        let (mut send, mut recv) = connection.accept_bi().await.unwrap();
        let _: Opening = wire::recv(&mut recv).await.unwrap();
        let own = proof(&mallory, &connection);
        let call = serde_json::json!({"proof": own, "request": {"want": "look"}});
        wire::send(&mut send, &call).await.unwrap();
        is_thrown_out(&mut recv).await;
        joined.close().await;

        phone.look("computer").await.unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_proof_works_once_for_one_side_of_one_connection() {
    within(async {
        let (_scene, phone) = Scene::new(None).await;
        let (first, _, _, one) = dial(&phone).await;
        let overheard = proof(&phone, &first);
        let (second, mut send, mut recv, other) = dial(&phone).await;
        let host = *phone.devices.public_key().as_bytes();
        let computer = phone.devices.device("computer").unwrap().key;
        let computer = iroh::PublicKey::from_bytes(&computer).unwrap();
        // What the computer checks, done here by hand.
        check_proof(&overheard, &first, Role::Guest, &computer, &host).unwrap();
        for (connection, role) in [(&second, Role::Guest), (&first, Role::Host)] {
            assert!(check_proof(&overheard, connection, role, &computer, &host).is_err());
        }
        for nonsense in ["", "00", &"0".repeat(128), &"é".repeat(64)] {
            assert!(check_proof(nonsense, &first, Role::Guest, &computer, &host).is_err());
        }
        // And what it does.
        let call = serde_json::json!({"proof": overheard, "request": {"want": "look"}});
        wire::send(&mut send, &call).await.unwrap();
        is_thrown_out(&mut recv).await;
        drop((one, other));
        phone.look("computer").await.unwrap();
    })
    .await;
}

/// What `write` sends ends the call, asks nobody, and leaves the computer
/// reachable. A failed call costs a pause of two seconds.
///
/// Each runs as a task of its own: together they are too large for one stack.
fn is_refused<F>(
    write: impl FnOnce(String, SendStream) -> F + Send + 'static,
) -> tokio::task::JoinHandle<()>
where
    F: std::future::Future<Output = SendStream> + Send + 'static,
{
    tokio::spawn(check_refusal(write))
}

async fn check_refusal<F>(write: impl FnOnce(String, SendStream) -> F)
where
    F: std::future::Future<Output = SendStream>,
{
    let (mut scene, phone) = Scene::new(None).await;
    let (connection, send, mut recv, joined) = dial(&phone).await;
    let _send = write(proof(&phone, &connection), send).await;
    is_thrown_out(&mut recv).await;
    drop(joined);
    assert!(scene.questions.try_recv().is_err(), "somebody was asked");
    phone.look("computer").await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nonsense_ends_the_call_and_nothing_else() {
    let one_file = serde_json::json!({"name": "../x", "size": 1, "checksum": "0"});
    let nonsense = [
        serde_json::json!({"want": "everything"}),
        serde_json::json!({"want": "port", "port": 70000}),
        serde_json::json!({"want": "port", "port": 1, "host": "10.0.0.1"}),
        serde_json::json!({"want": "terminal", "columns": 80, "rows": 24, "program": "x"}),
        serde_json::json!({"want": "files", "files": []}),
        serde_json::json!({"want": "files", "files": [one_file]}),
        serde_json::json!(null),
    ];
    let requests = nonsense.map(|request| {
        is_refused(|proof, mut send| async move {
            let call = serde_json::json!({"proof": proof, "request": request});
            wire::send(&mut send, &call).await.unwrap();
            send
        })
    });
    let damaged: [&[u8]; 3] = [&[255; 4], &[0, 0, 0, 3, b'{', b'{', 0xff], &[0, 0, 0, 0]];
    let damaged = damaged.map(|bytes| {
        is_refused(move |_, mut send| async move {
            send.write_all(bytes).await.unwrap();
            send
        })
    });
    let all = async {
        for checking in requests.into_iter().chain(damaged) {
            checking.await.unwrap();
        }
    };
    within(all).await;
}

/// The computer is told about an accepted terminal, but its stream never comes.
#[tokio::test(flavor = "multi_thread")]
async fn an_approval_cannot_be_saved_up() {
    use super::terminal::End;
    if super::shell::availability().unwrap() == super::shell::Availability::No {
        return; // Nobody gets that far.
    }
    let _turn = TERMINAL.lock().await;
    within(async {
        let (mut scene, phone) = Scene::new(None).await;
        let ask = Request::Terminal {
            columns: 80,
            rows: 24,
        };
        let mut called = phone.call("computer", ask).await.unwrap();
        let Some(Incoming::Terminal(request)) = scene.questions.recv().await else {
            panic!("not a terminal")
        };
        let context = OperationContext::default();
        let mut events = context.subscribe();
        let hosting = tokio::spawn(async move { request.accept(&context).await });
        assert!(matches!(
            called.reply(&phone.context).await.unwrap(),
            Reply::Accepted
        ));
        while !matches!(
            events.recv().await.unwrap(),
            crate::SessionEvent::TerminalOpened { .. }
        ) {}
        // It still waits for the stream, and does not have to.
        let began = std::time::Instant::now();
        scene.computer.stop_terminals().await.unwrap();
        assert_eq!(hosting.await.unwrap().unwrap(), End::Stopped);
        assert!(began.elapsed() < Duration::from_secs(8));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_needs_the_unlock_it_was_paired_with() {
    let finger = Arc::new(Finger::new());
    let key = finger.public_key().unwrap();
    let _turn = TERMINAL.lock().await;
    within(async {
        if super::shell::availability().unwrap() == super::shell::Availability::No {
            return; // Nobody gets that far.
        }
        let (mut scene, phone) = Scene::new(Some(key)).await;
        let context = phone.context.clone();
        let ask = Request::Terminal {
            columns: 80,
            rows: 24,
        };
        // The right key, over what an earlier connection was asked to sign.
        let mut called = phone.call("computer", ask.clone()).await.unwrap();
        let Reply::Unlock { challenge } = called.reply(&context).await.unwrap() else {
            panic!("no unlock was wanted")
        };
        called
            .unlock(Some(finger.clone()), challenge)
            .await
            .unwrap();
        let Some(Incoming::Terminal(request)) = scene.questions.recv().await else {
            panic!("not a terminal")
        };
        assert!(request.is_unlocked());
        drop((request, called));

        let old = finger
            .sign(&super::unlock::message(&[0; 32], &challenge), "")
            .unwrap();
        let mut called = loop {
            match phone.call("computer", ask.clone()).await {
                Ok(called) => break called,
                Err(error) => assert!(error.downcast_ref::<CallError>().is_some()),
            }
        };
        let answer = Unlocked {
            signature: Some(old),
        };
        let Reply::Unlock { .. } = called.reply(&context).await.unwrap() else {
            panic!("no unlock was wanted")
        };
        wire::send(&mut called.send, &answer).await.unwrap();
        let refused = called.reply(&context).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&CallError::NotAllowed));
        assert!(scene.questions.try_recv().is_err(), "somebody was asked");

        // Now it has to wait, even with the right key.
        let again = phone.terminal("computer", 80, 24, Some(finger)).await;
        let again = again.map(drop).unwrap_err();
        assert_eq!(again.downcast_ref(), Some(&CallError::Busy));
        // Without a key at all, this side does not even try.
        assert!(phone.terminal("computer", 80, 24, None).await.is_err());
    })
    .await;
}

/// Otherwise a device could wear somebody down: a picture that nobody is asked
/// about, and then the next question.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_yes_of_a_person_forgets_refusals() {
    within(async {
        let (mut scene, phone) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        let picture = scene.folder.join("a.png");
        std::fs::write(&picture, b"picture").unwrap();
        for unasked in [true, false] {
            // Refused twice, and the pause is over.
            let key = (known.clone(), Permission::Files);
            let now = std::time::Instant::now();
            super::reach::refusals(|all| all.insert(key.clone(), (2, now)));
            if unasked {
                scene.computer.allow_unasked_files(&known).await.unwrap();
            }
            let source = crate::transfer::Source::open(&picture).await.unwrap();
            let phone = phone.clone();
            let sending =
                tokio::spawn(async move { phone.send_files("computer", vec![source]).await });
            let Some(Incoming::Files(mut request)) = scene.questions.recv().await else {
                panic!("not files")
            };
            if unasked {
                assert!(request.needs_no_answer().await);
            }
            let folder = scene.folder.join(unasked.to_string());
            let context = OperationContext::default();
            let conflict = crate::transfer::OnConflict::KeepBoth;
            let got = request.accept(&folder, &[0], conflict, &context).await;
            assert_eq!(got.unwrap().len(), 1);
            sending.await.unwrap().unwrap();
            let left = super::reach::refusals(|all| all.get(&key).map(|it| it.0));
            assert_eq!(left, unasked.then_some(2));
        }
    })
    .await;
}

/// To say that text was only copied must not be a way around a question, or a way
/// to ask one.
#[tokio::test(flavor = "multi_thread")]
async fn copied_text_needs_its_own_permission_until_the_end() {
    within(async {
        let (mut scene, phone) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        let text = || super::clipboard::Text::new("copied".into()).unwrap();
        // Text may be sent, but not without a question.
        let clipboard = Permission::Clipboard;
        scene.computer.allow(&known, clipboard).await.unwrap();
        let there = phone.devices.find("computer").unwrap().id;
        // Nothing leaves without the permission on this side.
        let refused = phone.share_copied("computer", &text()).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&CallError::Removed));
        phone.devices.allow(&there, clipboard).await.unwrap();
        phone.devices.allow_unasked_text(&there).await.unwrap();
        let refused = phone.share_copied("computer", &text()).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&CallError::NotAllowed));
        assert!(scene.questions.try_recv().is_err(), "somebody was asked");

        // Turned off while it is on its way, on either side. Neither a refusal
        // nor a question that is open stands in its way before that.
        let key = (known.clone(), clipboard);
        let later = std::time::Instant::now() + Duration::from_secs(600);
        super::reach::refusals(|all| all.insert(key, (3, later)));
        for here in [true, false] {
            scene.computer.allow_unasked_text(&known).await.unwrap();
            phone.devices.allow_unasked_text(&there).await.unwrap();
            let sharing = {
                let phone = phone.clone();
                tokio::spawn(async move { phone.share_copied("computer", &text()).await })
            };
            let Some(Incoming::Clipboard(mut request)) = scene.questions.recv().await else {
                panic!("no text")
            };
            assert!(request.is_copied() && request.needs_no_answer().await);
            match here {
                true => scene.computer.deny_unasked_text(&known).await.unwrap(),
                false => phone.devices.deny_unasked_text(&there).await.unwrap(),
            }
            if !here {
                // The caller ends it by itself.
                assert!(sharing.await.unwrap().is_err());
                request.turn_away().await;
                continue;
            }
            let context = OperationContext::default();
            let take = |_| async { panic!("it was taken") };
            assert!(request.accept(take, &context).await.is_err());
            assert!(sharing.await.unwrap().is_err());
        }

        // Without the permission for text there is none for this.
        scene.computer.allow_unasked_text(&known).await.unwrap();
        scene.computer.deny(&known, clipboard).await.unwrap();
        assert!(scene.computer.allow_unasked_text(&known).await.is_err());
        scene.computer.allow(&known, clipboard).await.unwrap();
        assert!(!scene.computer.find("phone").unwrap().unasked_text);
    })
    .await;
}

#[tokio::test]
async fn notifications_need_a_yes_on_both_sides() {
    within(async {
        let (mut scene, phone) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        let there = phone.devices.find("computer").unwrap().id;
        let all = vec![super::mirror::Notification::new("Chat", "Anna", "hello").unwrap()];
        // Nothing leaves unless that device was chosen here.
        let refused = phone.notify("computer", &all).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&CallError::Removed));
        let permission = Permission::Notifications;
        scene.computer.deny(&known, permission).await.unwrap();
        phone.devices.send_notifications(&there).await.unwrap();
        let refused = phone.notify("computer", &all).await.unwrap_err();
        assert_eq!(refused.downcast_ref(), Some(&CallError::NotAllowed));

        for stop in ["nobody", "there", "here"] {
            scene.computer.allow(&known, permission).await.unwrap();
            phone.devices.send_notifications(&there).await.unwrap();
            let sending = {
                let (phone, all) = (phone.clone(), all.clone());
                tokio::spawn(async move { phone.notify("computer", &all).await })
            };
            let Some(Incoming::Notify(request)) = scene.questions.recv().await else {
                panic!("none came")
            };
            match stop {
                "there" => scene.computer.deny(&known, permission).await.unwrap(),
                "here" => phone.devices.stop_notifications(&there).await.unwrap(),
                _ => {}
            }
            if stop == "here" {
                assert!(sending.await.unwrap().is_err());
                request.turn_away().await;
                continue;
            }
            let context = OperationContext::default();
            let mut shown = vec![];
            let taken = request.accept(
                |all| {
                    shown = all;
                    std::future::ready(Ok(()))
                },
                &context,
            );
            let taken = taken.await.is_ok();
            assert_eq!(taken, stop == "nobody");
            assert_eq!(sending.await.unwrap().is_ok(), taken);
            assert_eq!(shown.len(), usize::from(taken));
        }
        // Giving it back is a new permission.
        assert!(!phone.devices.find("computer").unwrap().notified);
    })
    .await;
}

/// Sends everything back, over TCP and over UDP.
async fn echo() -> std::net::SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (tcp, udp) = loop {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        // Packets go to the same number here, which may be taken.
        if let Ok(udp) = tokio::net::UdpSocket::bind(tcp.local_addr().unwrap()).await {
            break (tcp, udp);
        }
    };
    let address = tcp.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = tcp.accept().await {
            tokio::spawn(async move {
                let mut all = [0; 1000];
                while let Ok(length @ 1..) = stream.read(&mut all).await {
                    stream.write_all(&all[..length]).await.unwrap();
                }
            });
        }
    });
    tokio::spawn(async move {
        let mut packet = [0; 2000];
        while let Ok((length, from)) = udp.recv_from(&mut packet).await {
            let _ = udp.send_to(&packet[..length], from).await;
        }
    });
    address
}

#[tokio::test]
async fn a_tv_near_another_device() {
    use super::tv::Near;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    within(async {
        let (mut scene, phone) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        scene.computer.deny(&known, Permission::Tv).await.unwrap();
        let refused = phone.tv_helper("computer").await.err().unwrap();
        assert_eq!(refused.downcast_ref(), Some(&CallError::NotAllowed));
        scene.computer.allow(&known, Permission::Tv).await.unwrap();

        let mut tvs = vec![];
        for id in ["one", "two"] {
            tvs.push(Near {
                id: id.into(),
                name: format!("TV {id}"),
                model: "Test".into(),
                address: echo().await,
            });
        }
        let calling = {
            let phone = phone.clone();
            tokio::spawn(async move { phone.tv_helper("computer").await })
        };
        let Some(Incoming::Tv(request)) = scene.questions.recv().await else {
            panic!("none came")
        };
        let (ports, context) = (tvs.clone(), OperationContext::default());
        let helping = tokio::spawn(async move {
            let find = || std::future::ready(tvs.clone());
            request.help(&context, find).await
        });
        let mut helper = calling.await.unwrap().unwrap();
        // Nothing that was not found there
        assert!(helper.connect("one").await.is_err());
        let names: Vec<_> = helper.find().await.unwrap();
        let names: Vec<_> = names.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["TV one", "TV two"]);
        assert!(helper.connect("three").await.is_err());

        let mut last = None;
        for tv in &ports {
            let mut way = helper.connect(&tv.id).await.unwrap();
            let sent: Vec<u8> = (0..200_000).map(|it| it as u8).collect();
            let (mut from, mut to) = tokio::io::split(way.stream);
            let all = sent.clone();
            tokio::spawn(async move {
                to.write_all(&all).await.unwrap();
                to
            });
            let mut got = vec![0; sent.len()];
            from.read_exact(&mut got).await.unwrap();
            assert!(got == sent);
            way.port.send(tv.address.port()).unwrap();
            // Any of them may get lost.
            let packet = vec![7; 1100];
            let answer = loop {
                way.send.send(vec![1; 1101]).await.unwrap();
                way.send.send(packet.clone()).await.unwrap();
                let wait = Duration::from_millis(300);
                if let Ok(it) = tokio::time::timeout(wait, way.receive.recv()).await {
                    break it.unwrap();
                }
            };
            assert!(answer == packet);
            last = Some(from);
        }

        scene.computer.deny(&known, Permission::Tv).await.unwrap();
        assert!(last.unwrap().read_u8().await.is_err());
        assert!(helper.find().await.is_err() && !helper.is_open());
        assert!(helping.await.unwrap().is_err());
    })
    .await;
}

#[tokio::test]
async fn the_screen_of_a_phone() {
    use super::phone::{Hand, Input, Phase, PhoneKey, Picture, Screen, Status, Wish};
    use super::terminal::End;
    use tokio::sync::{mpsc, watch};
    within(async {
        // The one with questions is the phone here.
        let (mut scene, computer) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        scene
            .computer
            .deny(&known, Permission::Phone)
            .await
            .unwrap();
        let refused = computer.phone("computer").await.err().unwrap();
        assert_eq!(refused.downcast_ref(), Some(&CallError::NotAllowed));
        for stop in ["there", "here", "android", "blocked", "permission"] {
            scene
                .computer
                .allow(&known, Permission::Phone)
                .await
                .unwrap();
            let calling = {
                let computer = computer.clone();
                tokio::spawn(async move { computer.phone("computer").await })
            };
            let Some(Incoming::Phone(request)) = scene.questions.recv().await else {
                panic!("none came")
            };
            let (screen, shown) = Screen::new();
            let (pictures, sounds) = (screen.pictures.clone(), screen.sounds.clone());
            let (wishes, mut wanted) = mpsc::channel(16);
            let (status, now) = watch::channel(Status::default());
            let context = OperationContext::default();
            let sharing = {
                let context = context.clone();
                tokio::spawn(async move {
                    let working = request.accept(&context, shown, wishes, now);
                    working.await
                })
            };
            let far = calling.await.unwrap().unwrap();
            let (hands, todo) = mpsc::channel(16);
            let (seen, mut arrived) = mpsc::channel(16);
            let (told, mut heard) = mpsc::unbounded_channel();
            let (play, mut played) = mpsc::unbounded_channel();
            let using = tokio::spawn(async move {
                let show = |it: Picture| {
                    let seen = seen.clone();
                    async move { seen.send(it).await.unwrap() }
                };
                let play = |it| play.send(it).unwrap();
                far.run(todo, show, play, |it| told.send(it).unwrap()).await
            });
            assert!(matches!(wanted.recv().await, Some(Wish::Bits(_))));
            let picture = |is_whole, size| Picture {
                is_whole,
                width: 720,
                height: 1600,
                data: vec![7; size],
            };
            // The first one has to be a whole one.
            pictures.send(picture(false, 10)).await.unwrap();
            pictures.send(picture(true, 200_000)).await.unwrap();
            pictures.send(picture(false, 3)).await.unwrap();
            assert_eq!(arrived.recv().await, Some(picture(true, 200_000)));
            assert_eq!(arrived.recv().await, Some(picture(false, 3)));
            for piece in [vec![1; 250], vec![2]] {
                sounds.send(piece.clone()).await.unwrap();
                assert_eq!(played.recv().await, Some(piece));
            }
            // It can still be seen without.
            drop(sounds);
            hands.send(Hand::Whole).await.unwrap();
            assert_eq!(wanted.recv().await, Some(Wish::Whole));
            let phase = Phase::Down;
            let touch = Input::Touch {
                phase,
                x: 1,
                y: 65535,
            };
            let back = Input::Key {
                key: PhoneKey::Back,
            };
            for input in [touch.clone(), back] {
                hands.send(Hand::Act(input.clone())).await.unwrap();
                assert_eq!(wanted.recv().await, Some(Wish::Input(input)));
            }
            assert_eq!(heard.recv().await, Some(Status::default()));
            let touches = Status {
                paused: false,
                touches: true,
                types: true,
            };
            status.send_replace(touches);
            assert_eq!(heard.recv().await, Some(touches));

            let mut hands = Some(hands);
            let mut pictures = Some(pictures);
            let end = match stop {
                "there" => {
                    hands.take();
                    End::Left
                }
                "here" => {
                    context.cancellation_token().cancel();
                    End::Stopped
                }
                "android" => {
                    screen.end();
                    End::Stopped
                }
                // The other side takes none any more, and wants to go on with
                // its hands.
                "blocked" => {
                    let pictures = pictures.take().unwrap();
                    let filling = tokio::spawn(async move {
                        while pictures.send(picture(true, 3_000_000)).await.is_ok() {}
                    });
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    screen.end();
                    let input = touch.clone();
                    hands.take().unwrap().send(Hand::Act(input)).await.unwrap();
                    assert_eq!(sharing.await.unwrap().unwrap(), End::Stopped);
                    while let Some(wish) = wanted.recv().await {
                        assert!(!matches!(wish, Wish::Input(_)), "{wish:?}");
                    }
                    filling.await.unwrap();
                    drop(arrived);
                    let _ = using.await;
                    continue;
                }
                _ => {
                    scene
                        .computer
                        .deny(&known, Permission::Phone)
                        .await
                        .unwrap();
                    End::Revoked
                }
            };
            assert_eq!(sharing.await.unwrap().unwrap(), end, "{stop}");
            assert_eq!(using.await.unwrap().unwrap(), end, "{stop}");
            assert!(wanted.recv().await.is_none());
        }
    })
    .await;
}

/// The network can bring the end of the streams before the reason for it.
#[tokio::test]
async fn the_reason_of_an_end_may_come_late() {
    use super::phone::Picture;
    use super::terminal::End;
    within(async {
        let (mut scene, computer) = Scene::new(None).await;
        let known = scene.computer.find("phone").unwrap().id;
        let allowed = scene.computer.allow(&known, Permission::Phone).await;
        allowed.unwrap();
        let using = tokio::spawn(async move {
            let far = computer.phone("computer").await.unwrap();
            let (_hands, todo) = mpsc::channel(1);
            let show = |_: Picture| std::future::ready(());
            far.run(todo, show, |_| {}, |_| {}).await
        });
        let Some(Incoming::Phone(request)) = scene.questions.recv().await else {
            panic!("none came")
        };
        let session = request.asked.accept().await.unwrap();
        drop(session.connection.accept_bi().await.unwrap());
        for _ in 0..2 {
            let mut stream = session.connection.open_uni().await.unwrap();
            stream.write_all(&[0]).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        session.end(End::Revoked).await;
        assert_eq!(using.await.unwrap().unwrap(), End::Revoked);
    })
    .await;
}

#[test]
fn damaged_messages_never_cause_a_panic() {
    let valid = [
        r#"{"proof":"00","request":{"want":"files","files":[{"name":"a","size":3,"checksum":"0"}]}}"#,
        r#"{"proof":"00","request":{"want":"terminal","columns":80,"rows":24}}"#,
        r#"{"reply":"view","view":{"permissions":["files"],"ports":[{"port":1,"protocol":"tcp","name":"x"}]}}"#,
        r#"{"reply":"unlock","challenge":"00"}"#,
        r#"{"signature":"00"}"#,
        r#"{"say":"connect","id":"1"}"#,
        r#"{"say":"seen","count":2}"#,
        r#"{"say":"act","input":{"do":"touch","phase":"down","x":1,"y":2}}"#,
        r#"{"paused":false,"touches":true}"#,
        r#"{"number":1,"port":1024}"#,
        r#"{"say":"found","tvs":[{"id":"1","name":"a","model":"b"}]}"#,
    ];
    for _ in 0..20_000 {
        let mut bytes = valid[rand::random_range(0..valid.len())]
            .as_bytes()
            .to_vec();
        for _ in 0..rand::random_range(1..6) {
            let at = rand::random_range(0..bytes.len());
            match rand::random_range(0..4) {
                0 => bytes[at] = rand::random(),
                1 => drop(bytes.remove(at)),
                2 => bytes.insert(at, bytes[at]),
                _ => bytes.truncate(at + 1),
            }
            if bytes.is_empty() {
                break;
            }
        }
        super::reach::fuzz_messages(&bytes);
        super::terminal::fuzz_frames(&bytes);
        super::remote::fuzz_actions(&bytes);
        super::tv::fuzz_tv(&bytes);
        super::phone::fuzz_phone(&bytes);
    }
}
