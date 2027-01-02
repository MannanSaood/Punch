//! Two apps on one computer do everything that their pages can ask for.

#[path = "../../punch-core/tests/common/mod.rs"]
mod common;
use common::{setup, switchboard};

use punch_app::tv::{Film, Taken};
use punch_app::*;
use punch_core::devices::find::Battery;
use punch_core::devices::phone::{Hand, Input, Phase, Picture, Screen as Shown, Wish};
use punch_core::devices::remote::{Action, Button, MediaKey};
use punch_core::devices::terminal::End;
use punch_core::devices::Permission;
use punch_core::ForwardProtocol;
use punch_tv::fake::{Fake, Mood};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::broadcast;

/// One device with a person who answers its questions.
struct Side {
    app: App,
    events: broadcast::Receiver<Event>,
    folder: PathBuf,
    /// What other devices did here.
    done: Arc<Mutex<Vec<Action>>>,
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

async fn within<T>(work: impl std::future::Future<Output = T>) -> T {
    let limit = Duration::from_secs(80);
    tokio::time::timeout(limit, work).await.expect("timed out")
}

impl Side {
    async fn new(server: &str, name: &str) -> Self {
        Self::with(server, name, None).await
    }

    async fn with(server: &str, name: &str, deliver: Option<Deliver>) -> Self {
        let options = Options {
            deliver,
            ..Options::default()
        };
        Self::with_options(server, name, options).await
    }

    async fn with_options(server: &str, name: &str, options: Options) -> Self {
        setup();
        let folder = std::env::temp_dir().join(format!("punch-app-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        // What a person set earlier.
        let home = folder.join("home");
        punch_core::private_fs::ensure_directory(&home).unwrap();
        let settings = format!(r#"{{"server":"{server}","chat_log":true}}"#);
        std::fs::write(home.join("app.json"), settings).unwrap();
        let copied = folder.join("clipboard");
        let clipboard: Clipboard = Arc::new(move |text, _| Ok(std::fs::write(&copied, text)?));
        let (opened, rang) = (folder.join("opened"), folder.join("rang"));
        let battery = Battery {
            percent: 80,
            charging: true,
        };
        let told = folder.join("told");
        let done = Arc::<Mutex<Vec<Action>>>::default();
        let doing = Arc::clone(&done);
        let app = App::new(Options {
            notify: Some(Arc::new(move |title, text| {
                let before = std::fs::read_to_string(&told).unwrap_or_default();
                Ok(std::fs::write(
                    &told,
                    format!("{before}{title} / {text}\n"),
                )?)
            })),
            control: Some(Arc::new(move || {
                let done = Arc::clone(&doing);
                Ok(Box::new(move |action: &Action| {
                    done.lock().unwrap().push(action.clone());
                    Ok(())
                }))
            })),
            clipboard: Some(clipboard),
            open_link: Some(Arc::new(move |link| Ok(std::fs::write(&opened, link)?))),
            ring: Some(Arc::new(move |name| {
                let before = std::fs::read_to_string(&rang).unwrap_or_default();
                Ok(std::fs::write(&rang, format!("{before}{name} "))?)
            })),
            battery: Some(Arc::new(move || Some(battery))),
            downloads: folder.join("downloads"),
            home: Some(home),
            ..options
        })
        .unwrap();
        app.set_name(name).await.unwrap();
        Self {
            events: app.subscribe(),
            app,
            folder,
            done,
        }
    }

    /// Wait for news. If none comes, say how things stand, because a test that
    /// only takes too long tells nobody why.
    async fn news(&mut self) {
        match tokio::time::timeout(Duration::from_secs(40), self.events.recv()).await {
            Ok(Ok(_) | Err(broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(error)) => panic!("{error}"),
            Err(_) => panic!("nothing happens: {:#?}", self.app.overview().sessions),
        }
    }

    async fn session(&mut self, id: &str, wanted: impl Fn(&Session) -> bool) -> Session {
        loop {
            let now = self.app.session(id).unwrap();
            if wanted(&now) {
                return now;
            }
            assert!(!now.state.is_over(), "{now:?}");
            self.news().await;
        }
    }

    async fn did(&self, all: &[Action]) {
        while self.done.lock().unwrap().len() < all.len() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(std::mem::take(&mut *self.done.lock().unwrap()), all);
    }

    async fn over(&mut self, id: &str) -> Session {
        self.session(id, |it| it.state.is_over()).await
    }

    async fn code(&mut self, id: &str) -> String {
        let session = self.session(id, |it| matches!(it.state, State::Code { .. }));
        match session.await.state {
            State::Code { code } => code,
            state => panic!("{state:?}"),
        }
    }

    async fn running(&mut self, id: &str) -> Session {
        self.session(id, |it| it.state == State::Running).await
    }

    async fn question(&mut self) -> Question {
        loop {
            if let Some(question) = self.app.overview().questions.into_iter().next() {
                return question;
            }
            self.news().await;
        }
    }

    /// Read the question, and then say this.
    async fn answer(&mut self, answer: Answer) -> Question {
        let question = self.question().await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        self.app.answer(&question.id, answer).unwrap();
        question
    }

    async fn yes(&mut self) -> Question {
        self.answer(yes()).await
    }

    async fn pick(&self, name: &str, content: &[u8]) -> String {
        let path = self.folder.join(name);
        std::fs::write(&path, content).unwrap();
        self.app.pick_path(path).await.unwrap().id
    }

    fn downloaded(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.folder.join("downloads").join(name)).unwrap()
    }
}

fn yes() -> Answer {
    Answer {
        yes: true,
        ..Answer::default()
    }
}

fn device(id: &str) -> Target {
    Target::Device { id: id.into() }
}

/// Pair the two, and give the second one `permissions` on the first. Returns
/// how each knows the other.
async fn pair(
    computer: &mut Side,
    phone: &mut Side,
    permissions: &[Permission],
) -> (String, String) {
    let hosting = computer.app.pair();
    let their_name = phone.app.this_device().await.unwrap().name;
    let code = computer.code(&hosting).await;
    let joining = phone.app.open_code(&code).unwrap();
    let (one, other) = tokio::join!(computer.yes(), phone.yes());
    match (one.ask, other.ask) {
        (Ask::Pair { words, name, .. }, Ask::Pair { words: same, .. }) => {
            assert_eq!(words, same);
            assert_eq!(name, their_name);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(computer.over(&hosting).await.state, State::Done);
    let joined = phone.over(&joining).await;
    assert_eq!((joined.kind, joined.state), (Kind::Pair, State::Done));

    let chosen = Answer {
        permissions: Some(permissions.to_vec()),
        ..yes()
    };
    let asked = computer.answer(chosen).await;
    assert!(matches!(asked.ask, Ask::Permissions { ref now, .. } if now.is_empty()));
    phone.answer(Answer::default()).await;
    let known = loop {
        let known = computer.app.list_devices().await.unwrap().remove(0);
        if known.permissions.len() == permissions.len() {
            break known.id;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let there = phone.app.list_devices().await.unwrap().remove(0);
    assert!(there.permissions.is_empty());
    while phone.app.online().await.unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    (known, there.id)
}

#[tokio::test(flavor = "multi_thread")]
async fn files_with_a_code_go_where_the_person_says() {
    within(async {
        let server = switchboard().await;
        let mut sender = Side::new(&server, "sender").await;
        let mut receiver = Side::new(&server, "receiver").await;
        let picked = [
            sender.pick("a.txt", b"first").await,
            sender.pick("b.exe", b"second").await,
            sender.pick("c.txt", b"third").await,
        ];
        let sending = sender.app.send(&picked, &Target::Code, 1).await.unwrap();
        let used = sender.app.send(&picked, &Target::Code, 1).await;
        assert_eq!(used.unwrap_err().code, Code::Unknown);
        let code = sender.code(&sending).await;

        std::fs::create_dir(receiver.folder.join("downloads")).unwrap();
        std::fs::write(receiver.folder.join("downloads/a.txt"), b"older").unwrap();
        let receiving = receiver.app.open_code(&code).unwrap();
        let question = receiver.question().await;
        let Ask::Files {
            files, existing, ..
        } = &question.ask
        else {
            panic!("{question:?}")
        };
        assert_eq!(existing, &[0]);
        let risks: Vec<_> = files.iter().map(|it| it.risk).collect();
        assert_eq!(risks, [Risk::Low, Risk::High, Risk::Low]);
        assert!(files.iter().all(|it| !it.fingerprint.is_empty()));
        // Nobody reads that fast.
        let hasty = receiver.app.answer(&question.id, yes());
        assert_eq!(hasty.unwrap_err().code, Code::TooSoon);
        receiver
            .answer(Answer {
                files: Some(vec![0, 2, 9]),
                ..yes()
            })
            .await;
        let late = receiver.app.answer(&question.id, yes());
        assert_eq!(late.unwrap_err().code, Code::TooLate);

        let received = receiver.over(&receiving).await;
        assert_eq!(received.state, State::Done);
        assert_eq!(received.kind, Kind::Receive);
        assert_eq!(received.saved, ["a (2).txt", "c.txt"]);
        assert!(received.connection.is_some());
        assert_eq!(receiver.downloaded("a.txt"), b"older");
        assert_eq!(receiver.downloaded("a (2).txt"), b"first");
        assert_eq!(receiver.downloaded("c.txt"), b"third");
        assert!(!receiver.folder.join("downloads/b.exe").exists());
        assert!(receiver.app.saved_at(&receiving, 1).unwrap().exists());
        assert_eq!(sender.over(&sending).await.state, State::Done);
        assert!(sender.app.retry(&sending).await.is_err());
        let past = sender.app.history().await.unwrap();
        assert!(past.iter().any(|it| it.kind == Kind::Send
            && it.device.is_empty()
            && it.outcome == Outcome::Done
            && it.files.len() == 3));
        receiver.app.dismiss(&receiving).unwrap();
        assert!(receiver.app.session(&receiving).is_err());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_no_and_a_wrong_code_are_told_apart() {
    within(async {
        let server = switchboard().await;
        let mut sender = Side::new(&server, "sender").await;
        let mut receiver = Side::new(&server, "receiver").await;
        let nonsense = receiver.app.open_code("12").unwrap_err();
        assert_eq!(nonsense.code, Code::InvalidCode);
        let nobody = receiver.app.open_code("9999-ABC-DEF").unwrap();
        match receiver.over(&nobody).await.state {
            State::Failed { error } => assert_eq!(error.code, Code::NobodyWaiting),
            state => panic!("{state:?}"),
        }
        let picked = sender.pick("a.txt", b"first").await;
        let sending = sender.app.send(&[picked], &Target::Code, 1).await.unwrap();
        let code = sender.code(&sending).await;
        let receiving = receiver.app.open_code(&code).unwrap();
        receiver.answer(Answer::default()).await;
        assert_eq!(receiver.over(&receiving).await.state, State::Declined);
        assert_eq!(sender.over(&sending).await.state, State::Declined);

        // Stopping while the code is shown.
        let picked = sender.pick("b.txt", b"second").await;
        let sending = sender.app.send(&[picked], &Target::Code, 1).await.unwrap();
        sender.code(&sending).await;
        assert!(sender.app.is_busy());
        sender.app.stop(&sending).await.unwrap();
        assert_eq!(sender.over(&sending).await.state, State::Stopped);
        assert!(!sender.app.is_busy());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_arrives_beside_one_of_the_same_name() {
    within(async {
        let server = switchboard().await;
        let mut sender = Side::new(&server, "sender").await;
        let mut receiver = Side::new(&server, "receiver").await;
        let folder = sender.folder.join("trip");
        std::fs::create_dir_all(folder.join("photos")).unwrap();
        std::fs::write(folder.join("photos/a.jpg"), b"picture").unwrap();
        std::fs::write(folder.join("photos/tool.exe"), b"program").unwrap();
        let picked = sender.app.pick_path(folder).await.unwrap();
        let about = picked.file.folder.clone().unwrap();
        assert_eq!((about.files, picked.file.size), (2, 14));
        assert_eq!(about.risky, ["photos/tool.exe"]);
        let ids = [picked.id];
        let sending = sender.app.send(&ids, &Target::Code, 1).await.unwrap();
        let code = sender.code(&sending).await;

        let older = receiver.folder.join("downloads/trip");
        std::fs::create_dir_all(&older).unwrap();
        std::fs::write(older.join("mine.txt"), b"mine").unwrap();
        let receiving = receiver.app.open_code(&code).unwrap();
        let question = receiver.yes().await;
        let sheet = question.sheet();
        assert!(sheet.careful && sheet.choices[0].detail.contains("photos/tool.exe"));
        let received = receiver.over(&receiving).await;
        assert_eq!(received.state, State::Done);
        assert_eq!(received.saved, ["trip (2)"]);
        assert_eq!(receiver.downloaded("trip (2)/photos/a.jpg"), b"picture");
        assert_eq!(std::fs::read_dir(&older).unwrap().count(), 1);
        assert_eq!(sender.over(&sending).await.state, State::Done);
        let past = receiver.app.history().await.unwrap();
        assert!(past
            .iter()
            .any(|it| it.files.len() == 1 && it.files[0].folder == Some(2)));
    })
    .await;
}

async fn allow_files(side: &mut Side, device: &str) {
    let (app, id) = (side.app.clone(), device.to_string());
    let allowed = vec![Permission::Files];
    let asking = tokio::spawn(async move { app.ask_permissions(&id, allowed).await });
    let answer = Answer {
        permissions: Some(vec![Permission::Files]),
        ..yes()
    };
    side.answer(answer).await;
    asking.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_stop_when_the_network_starts_to_cost_money() {
    within(async {
        let server = switchboard().await;
        // How often it is still free.
        let free = Arc::new(AtomicUsize::new(0));
        let left = Arc::clone(&free);
        let count = move || {
            let one_less = |it: usize| it.checked_sub(1);
            left.fetch_update(SeqCst, SeqCst, one_less).is_err()
        };
        let options = Options {
            metered: Some(Arc::new(count)),
            ..Options::default()
        };
        let mut computer = Side::with_options(&server, "computer", options).await;
        let mut phone = Side::new(&server, "phone").await;
        let (known, there) = pair(&mut computer, &mut phone, &[]).await;
        allow_files(&mut computer, &known).await;
        let (app, id) = (computer.app.clone(), known.clone());
        let asking = tokio::spawn(async move { app.ask_unasked_files(&id).await });
        computer.yes().await;
        assert!(asking.await.unwrap().unwrap());

        // Free when it starts, and not any more right after that.
        free.store(1, SeqCst);
        let picked = [phone.pick("large.jpg", &vec![7; 20_000_000]).await];
        let to = device(&there);
        let sending = phone.app.send(&picked, &to, 1).await.unwrap();
        assert_ne!(phone.over(&sending).await.state, State::Done);
        let received = computer.app.overview().sessions.into_iter();
        let received = received.last().unwrap();
        let got = computer.over(&received.id).await;
        let State::Failed { error } = &got.state else {
            panic!("{got:?}");
        };
        assert!(error.message.contains("costs money"), "{error:?}");
        assert!(got.unasked && got.saved.is_empty(), "{got:?}");

        // Then a person decides.
        let sending = phone.app.retry(&sending).await.unwrap();
        let question = computer.yes().await;
        assert!(matches!(question.ask, Ask::Files { .. }));
        assert_eq!(phone.over(&sending).await.state, State::Done);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn several_devices_get_the_same_files_and_each_decides_for_itself() {
    within(async {
        let server = switchboard().await;
        let mut phone = Side::new(&server, "phone").await;
        let mut yes_side = Side::new(&server, "laptop").await;
        let mut no_side = Side::new(&server, "office").await;
        let mut later = Side::new(&server, "studio").await;
        let files = [Permission::Files];
        pair(&mut yes_side, &mut phone, &files).await;
        pair(&mut no_side, &mut phone, &files).await;
        let (known, _) = pair(&mut later, &mut phone, &[]).await;
        let mut all = vec![];
        for it in phone.app.list_devices().await.unwrap() {
            all.push(it.id);
        }
        assert_eq!(all.len(), 3);

        let picked = [phone.pick("plan.txt", b"the plan").await];
        assert!(phone.app.send_to_all(&picked, &[]).await.is_err());
        let group = phone.app.send_to_all(&picked, &all).await.unwrap();
        // They cannot be sent twice by accident.
        assert!(phone.app.send_to_all(&picked, &all).await.is_err());
        let members = |side: &Side| {
            let all = side.app.overview().sessions.into_iter();
            all.filter(|it| it.group.as_ref() == Some(&group))
                .map(|it| (it.peer.clone().unwrap().name, it.id))
                .collect::<std::collections::HashMap<_, _>>()
        };
        let sessions = members(&phone);
        assert_eq!(sessions.len(), 3);
        let (accepted, declined) = tokio::join!(yes_side.yes(), no_side.answer(Answer::default()));
        for it in [accepted, declined] {
            assert!(matches!(it.ask, Ask::Files { .. }));
        }
        assert_eq!(phone.over(&sessions["laptop"]).await.state, State::Done);
        assert_eq!(phone.over(&sessions["office"]).await.state, State::Declined);
        assert_eq!(yes_side.downloaded("plan.txt"), b"the plan");
        let failed = phone.over(&sessions["studio"]).await;
        assert!(matches!(failed.state, State::Failed { .. }), "{failed:?}");

        // Only that one again. It stays with the others.
        allow_files(&mut later, &known).await;
        let again = phone.app.retry(&sessions["studio"]).await.unwrap();
        later.yes().await;
        assert_eq!(phone.over(&again).await.state, State::Done);
        assert_eq!(later.downloaded("plan.txt"), b"the plan");
        let now = members(&phone);
        assert_eq!((now.len(), &now["studio"]), (3, &again));
    })
    .await;
}

/// Enter a code for a group, and wait until a name is wanted.
async fn enter(side: &mut Side, code: &str) -> Session {
    let id = side.app.open_code(code).unwrap();
    side.session(&id, |it| it.state == State::Joining).await
}

/// The session of the host with the person of this name.
fn person(side: &Side, group: &str, name: &str) -> Session {
    let mut all = side.app.overview().sessions.into_iter();
    let its =
        |it: &Session| it.group.as_deref() == Some(group) && it.guest.as_deref() == Some(name);
    all.find(its).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn files_of_several_people_go_into_a_folder_each() {
    within(async {
        let server = switchboard().await;
        let mut host = Side::new(&server, "studio").await;
        let mut guests = [
            Side::new(&server, "one").await,
            Side::new(&server, "two").await,
            Side::new(&server, "three").await,
        ];
        let group = host.app.collect();
        let code = host.code(&group).await;
        let mut sessions = vec![];
        for guest in &mut guests {
            let its = enter(guest, &code).await;
            assert_eq!(
                (its.kind, its.guest.as_deref()),
                (Kind::Send, Some("studio"))
            );
            sessions.push(its);
        }
        // Two of them call themselves the same. The name of a folder is never a path.
        let names = ["../Ann", "../Ann", "Bo"];
        for ((guest, its), name) in guests.iter().zip(&sessions).zip(names) {
            let picked = [guest.pick("notes.txt", its.id.as_bytes()).await];
            assert!(guest.app.join_group(&its.id, " \u{200b}", &picked).is_err());
            assert!(guest.app.join_group(&its.id, name, &[]).is_err());
            guest.app.join_group(&its.id, name, &picked).unwrap();
            assert!(guest.app.join_group(&its.id, name, &picked).is_err());
        }
        for _ in names {
            let asked = host.question().await;
            // However many wait, there is one question at a time.
            assert_eq!(host.app.overview().questions.len(), 1);
            let Ask::Files {
                guest: Some(guest),
                folder,
                ..
            } = &asked.ask
            else {
                panic!("{asked:?}");
            };
            assert!(asked.peer.is_none());
            let same = sessions.iter().filter(|it| it.words == guest.words).count();
            assert_eq!((same, guest.words.len()), (1, 4));
            assert!(!folder.contains(".."), "{folder}");
            let its = asked.session.clone().unwrap();
            let answer = match guest.name.as_str() {
                "Bo" => Answer::default(),
                _ => yes(),
            };
            host.answer(answer).await;
            host.over(&its).await;
        }
        for ((guest, its), name) in guests.iter_mut().zip(&sessions).zip(names) {
            let wanted = match name {
                "Bo" => State::Declined,
                _ => State::Done,
            };
            assert_eq!(guest.over(&its.id).await.state, wanted);
        }
        let all = ["_Ann", "_Ann (2)"].map(|it| host.downloaded(&format!("{it}/notes.txt")));
        assert!(all.iter().all(|it| !it.is_empty()));
        let folders = std::fs::read_dir(host.folder.join("downloads")).unwrap();
        assert_eq!(folders.count(), 2);

        // Nothing is kept about somebody who was not answered.
        let its = enter(&mut guests[0], &code).await;
        let picked = [guests[0].pick("more.txt", b"more").await];
        let name = "Gone \u{201d}soon";
        guests[0].app.join_group(&its.id, name, &picked).unwrap();
        let asked = host.question().await;
        let title = asked.sheet().title;
        assert!(title.starts_with("\u{201c}Gone 'soon\u{201d} "), "{title}");
        guests[0].app.stop(&its.id).await.unwrap();
        host.over(&asked.session.unwrap()).await;
        let past = host.app.history().await.unwrap();
        assert!(past.iter().any(|it| it.guest == "Bo"));
        assert!(!past.iter().any(|it| it.guest.starts_with("Gone")));

        // The code ends, and who was there stays in the list.
        host.app.stop(&group).await.unwrap();
        assert_eq!(host.over(&group).await.state, State::Stopped);
        assert_eq!(person(&host, &group, "Bo").state, State::Declined);
        let past = host.app.history().await.unwrap();
        assert!(past
            .iter()
            .any(|it| it.guest == "Bo" && it.device.is_empty()));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn several_people_get_the_same_files_with_one_code() {
    within(async {
        let server = switchboard().await;
        let mut host = Side::new(&server, "studio").await;
        let mut ann = Side::new(&server, "one").await;
        let mut bo = Side::new(&server, "two").await;
        let picked = [host.pick("plan.txt", b"the plan").await];
        let group = host.app.hand_out(&picked).unwrap();
        let code = host.code(&group).await;
        let (at_ann, at_bo) = (enter(&mut ann, &code).await, enter(&mut bo, &code).await);
        // Nobody sees what there is before they were let in.
        assert_eq!((at_ann.kind, at_ann.files.len()), (Kind::Receive, 0));
        ann.app.join_group(&at_ann.id, "Ann", &[]).unwrap();
        let asked = host.yes().await;
        let Ask::LetIn {
            guest,
            files: 1,
            bytes: 8,
        } = asked.ask
        else {
            panic!("{asked:?}");
        };
        assert_eq!((guest.name.as_str(), &guest.words), ("Ann", &at_ann.words));
        // The other one does not have to wait for this one.
        bo.app.join_group(&at_bo.id, "Bo", &[]).unwrap();
        host.answer(Answer::default()).await;
        assert_eq!(bo.over(&at_bo.id).await.state, State::Declined);
        let asked = ann.yes().await;
        assert!(matches!(asked.ask, Ask::Files { guest: None, .. }));
        assert_eq!(ann.over(&at_ann.id).await.state, State::Done);
        assert_eq!(ann.downloaded("plan.txt"), b"the plan");
        let its = person(&host, &group, "Ann").id;
        assert_eq!(host.over(&its).await.state, State::Done);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_gets_the_folder_of_a_person_in_one_piece() {
    within(async {
        let server = switchboard().await;
        let moved = Arc::new(Mutex::new(vec![]));
        let log = Arc::clone(&moved);
        let deliver: Deliver = Arc::new(move |path| {
            let files = std::fs::read_dir(path)?.count();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            log.lock().unwrap().push((name.clone(), files));
            std::fs::remove_dir_all(path)?;
            Ok(name)
        });
        let mut phone = Side::with(&server, "phone", Some(deliver)).await;
        let mut ann = Side::new(&server, "one").await;
        let group = phone.app.collect();
        let code = phone.code(&group).await;
        let its = enter(&mut ann, &code).await;
        let picked = [ann.pick("a.txt", b"a").await, ann.pick("b.txt", b"b").await];
        ann.app.join_group(&its.id, "Ann", &picked).unwrap();
        phone.yes().await;
        ann.over(&its.id).await;
        let id = person(&phone, &group, "Ann").id;
        assert_eq!(phone.over(&id).await.saved, ["Ann"]);
        assert_eq!(*moved.lock().unwrap(), [("Ann".to_string(), 2)]);

        // What was left when the app ended, without what had not arrived.
        let folder = phone.folder.join("downloads");
        for name in [
            "Bo/c.txt",
            "Bo/d.txt.01.punch_partial",
            "Cy/e.txt.02.punch_partial",
        ] {
            std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            std::fs::write(folder.join(name), b"data").unwrap();
        }
        let mut late = phone.app.late();
        phone.app.start().await.unwrap();
        late.changed().await.unwrap();
        assert_eq!(*late.borrow(), ["Bo"]);
        assert_eq!(moved.lock().unwrap()[1..], [("Bo".to_string(), 1)]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_come_without_a_question_only_after_a_yes() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let (known, there) = pair(&mut computer, &mut phone, &[]).await;
        let to = device(&there);
        // Not before it may send files at all.
        let error = computer.app.ask_unasked_files(&known).await.unwrap_err();
        assert_eq!(error.code, Code::NeedsPermission);
        allow_files(&mut computer, &known).await;

        // It was off, and a no leaves it off.
        for wanted in [false, true] {
            let (app, id) = (computer.app.clone(), known.clone());
            let asking = tokio::spawn(async move { app.ask_unasked_files(&id).await });
            let answer = Answer {
                yes: wanted,
                ..Answer::default()
            };
            let question = computer.answer(answer).await;
            assert!(question.sheet().careful);
            assert_eq!(asking.await.unwrap().unwrap(), wanted);
            let now = computer.app.list_devices().await.unwrap();
            assert_eq!(now[0].unasked_files, wanted);
        }

        let received = |side: &Side| {
            let mut all = side.app.overview().sessions.into_iter();
            all.rfind(|it| it.kind == Kind::Receive)
        };
        let folder = phone.folder.join("trip");
        std::fs::create_dir_all(folder.join("day 1")).unwrap();
        std::fs::write(folder.join("day 1/b.jpg"), b"b").unwrap();
        let picked = [
            phone.pick("a.jpg", b"picture").await,
            phone.app.pick_path(folder.clone()).await.unwrap().id,
        ];
        let sending = phone.app.send(&picked, &to, 1).await.unwrap();
        assert_eq!(phone.over(&sending).await.state, State::Done);
        let id = received(&computer).unwrap().id;
        let got = computer.over(&id).await;
        assert!(got.unasked && got.state == State::Done, "{got:?}");
        assert_eq!(computer.downloaded("a.jpg"), b"picture");
        assert_eq!(computer.downloaded("trip/day 1/b.jpg"), b"b");
        let past = computer.app.history().await.unwrap();
        assert!(past
            .iter()
            .any(|it| it.kind == Kind::Receive && it.unattended));

        // One file that is anything else is enough for a question about all.
        std::fs::write(folder.join("day 1/c.pdf"), b"c").unwrap();
        let picked = [
            phone.pick("d.jpg", b"d").await,
            phone.app.pick_path(folder).await.unwrap().id,
        ];
        let sending = phone.app.send(&picked, &to, 1).await.unwrap();
        let question = computer.yes().await;
        assert!(matches!(question.ask, Ask::Files { .. }));
        assert_eq!(phone.over(&sending).await.state, State::Done);
        let got = computer.over(&question.session.unwrap()).await;
        assert!(!got.unasked, "{got:?}");

        // Enough for a day. Then a person decides, and turning it off meanwhile
        // does not end what that person approved.
        let folder = phone.folder.join("many");
        for number in 0..500 {
            std::fs::create_dir_all(folder.join(number.to_string())).unwrap();
        }
        std::fs::write(folder.join("a.txt"), b"a").unwrap();
        let picked = [phone.app.pick_path(folder).await.unwrap().id];
        let sending = phone.app.send(&picked, &to, 1).await.unwrap();
        let question = computer.question().await;
        computer.app.deny_unasked_files(&known).await.unwrap();
        computer.yes().await;
        assert_eq!(phone.over(&sending).await.state, State::Done);
        let got = computer.over(&question.session.unwrap()).await;
        assert!(!got.unasked && got.state == State::Done, "{got:?}");
        assert!(computer.app.overview().questions.is_empty());
        let app = (computer.app.clone(), known.clone());
        let asking = tokio::spawn(async move { app.0.ask_unasked_files(&app.1).await });
        computer.yes().await;
        assert!(asking.await.unwrap().unwrap());

        // Taking the permission away takes this away too.
        computer.app.deny(&known, Permission::Files).await.unwrap();
        allow_files(&mut computer, &known).await;
        assert!(!computer.app.list_devices().await.unwrap()[0].unasked_files);
        let picked = [phone.pick("e.jpg", b"e").await];
        let sending = phone.app.send(&picked, &to, 1).await.unwrap();
        assert!(matches!(computer.yes().await.ask, Ask::Files { .. }));
        assert_eq!(phone.over(&sending).await.state, State::Done);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn text_gets_to_the_clipboard_only_with_a_permission_and_a_yes() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let allowed = [Permission::Clipboard];
        let (known, there) = pair(&mut computer, &mut phone, &allowed).await;
        let copied = computer.folder.join("clipboard");

        let secret = "correct horse\nbattery staple";
        let sent = phone.app.send_clipboard(&there, secret.into());
        let sent = sent.await.unwrap();
        let question = computer.yes().await;
        let (bytes, lines) = (secret.len() as u32, 2);
        let hidden = false;
        assert_eq!(
            question.ask,
            Ask::Clipboard {
                bytes,
                lines,
                hidden,
                link: None,
                opens: false,
            }
        );
        assert_eq!(phone.over(&sent).await.state, State::Done);
        let taken = computer.over(&question.session.unwrap()).await;
        assert_eq!(taken.state, State::Done);
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), secret);

        // It is known that it happened, and nothing else.
        for (side, kind) in [
            (&computer, Kind::ReceiveClipboard),
            (&phone, Kind::SendClipboard),
        ] {
            let past = side.app.history().await.unwrap();
            assert!(past.iter().any(|it| it.kind == kind), "{past:?}");
            for text in [format!("{past:?}"), format!("{:?}", side.app.overview())] {
                assert!(!text.contains("horse"), "{text}");
            }
        }

        std::fs::remove_file(&copied).unwrap();
        let sent = phone.app.send_clipboard(&there, "no".into()).await.unwrap();
        computer.answer(Answer::default()).await;
        assert_eq!(phone.over(&sent).await.state, State::Declined);
        assert!(!copied.exists());

        // The other direction was never allowed.
        let sent = computer.app.send_clipboard(&known, "no".into());
        let sent = sent.await.unwrap();
        match computer.over(&sent).await.state {
            State::Failed { error } => assert_eq!(error.code, Code::NotAllowed),
            state => panic!("{state:?}"),
        }
        assert!(phone.app.overview().questions.is_empty());
        assert!(phone.app.send_clipboard(&there, "\0".into()).await.is_err());

        // A shortcut for it is chosen by a person, and ends with the pairing.
        for wanted in [false, true] {
            let app = phone.app.clone();
            let to = there.clone();
            let choosing = tokio::spawn(async move { app.set_clipboard_to(Some(to)).await });
            let answer = Answer {
                yes: wanted,
                ..Answer::default()
            };
            assert_eq!(phone.answer(answer).await.ask, Ask::ClipboardKey);
            assert_eq!(choosing.await.unwrap().unwrap(), wanted);
            assert_eq!(phone.app.settings().clipboard_to.is_some(), wanted);
        }
        let app = phone.app.clone();
        let removing = tokio::spawn(async move { app.ask_remove(&there).await });
        phone.yes().await;
        assert!(removing.await.unwrap().unwrap());
        assert_eq!(phone.app.settings().clipboard_to, None);
    })
    .await;
}

/// Somebody copied these there, one right after the other. Waits until all of it
/// has arrived or was refused.
async fn copy(side: &Side, texts: &[&str]) {
    for text in texts {
        side.app.copied((*text).into()).await;
    }
    while side.app.is_sharing_text() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn share_clipboard(side: &mut Side, device: &str, yes: bool) -> Question {
    let (app, id) = (side.app.clone(), device.to_string());
    let asking = tokio::spawn(async move { app.ask_shared_clipboard(&id).await });
    let answer = Answer {
        yes,
        ..Answer::default()
    };
    let question = side.answer(answer).await;
    assert_eq!(asking.await.unwrap().unwrap(), yes);
    assert_eq!(side.app.shares_clipboard().await, yes);
    question
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_shows_where_it_leads_and_opens_only_then() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let allowed = [Permission::Clipboard];
        let (_, there) = pair(&mut computer, &mut phone, &allowed).await;
        let opened = computer.folder.join("opened");
        // As long as it may be. All of it is shown.
        let link = format!(
            "https://example.org?a=.www.example.com/{}",
            "b".repeat(2009)
        );
        let link = link.as_str();
        assert_eq!(link.len(), 2048);

        for chosen in [vec![], vec![0]] {
            // As if another app had shared it with this one.
            phone.app.offer_text(link.into()).unwrap();
            let offered = phone.app.overview().offered.unwrap();
            assert_eq!(offered.link.as_deref(), Some(link));
            let sent = phone.app.send_offered(&offered.id, &there).await.unwrap();
            assert_eq!(phone.app.overview().offered, None);
            let question = computer.question().await;
            let sheet = question.sheet();
            assert!(sheet.lines.contains(&link.to_string()), "{sheet:?}");
            assert!(sheet.lines[0].starts_with("A page of example.org. "));
            // Opening it is a decision of its own.
            assert!(!sheet.choices[0].chosen);
            assert!(!opened.exists());
            let open = !chosen.is_empty();
            let answer = question.answer(&Reply { yes: true, chosen }).unwrap();
            assert_eq!(answer.open, open);
            computer.answer(answer).await;
            assert_eq!(phone.over(&sent).await.state, State::Done);
            let taken = computer.over(&question.session.unwrap()).await;
            assert_eq!(taken.state, State::Done);
            let copied = std::fs::read_to_string(computer.folder.join("clipboard"));
            assert_eq!(copied.unwrap(), link);
            assert_eq!(opened.exists(), open);
        }
        assert_eq!(std::fs::read_to_string(&opened).unwrap(), link);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_who_may_find_a_phone_makes_it_ring_and_sees_the_battery() {
    within(async {
        let server = switchboard().await;
        let mut phone = Side::new(&server, "computer").await;
        let mut computer = Side::new(&server, "phone").await;
        let all = [Permission::Files, Permission::Clipboard];
        let (known, there) = pair(&mut phone, &mut computer, &all).await;
        let rung = phone.folder.join("rang");
        let rang = || std::fs::read_to_string(&rung).unwrap_or_default();

        let refused = computer.app.ring(&there).await.unwrap_err();
        assert_eq!(refused.code, Code::NotAllowed);
        assert_eq!(computer.app.look(&there).await.unwrap().battery, None);
        assert_eq!(rang(), "");

        let app = phone.app.clone();
        let asking =
            tokio::spawn(async move { app.ask_permissions(&known, vec![Permission::Find]).await });
        let all = vec![Permission::Files, Permission::Clipboard, Permission::Find];
        let answer = Answer {
            permissions: Some(all),
            ..yes()
        };
        let asked = phone.answer(answer).await;
        assert!(matches!(asked.ask, Ask::Permissions { rings: true, .. }));
        assert!(asking.await.unwrap().unwrap());
        for _ in 0..3 {
            computer.app.ring(&there).await.unwrap();
        }
        // Enough for a minute.
        let refused = computer.app.ring(&there).await.unwrap_err();
        assert_eq!(refused.code, Code::Declined);
        assert_eq!(rang(), "phone phone phone ");
        let battery = computer.app.look(&there).await.unwrap().battery;
        assert_eq!(battery.map(|it| it.percent), Some(80));
        assert!(phone.app.overview().questions.is_empty());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_go_only_where_somebody_wants_them() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let all = [Permission::Notifications];
        let (known, there) = pair(&mut computer, &mut phone, &all).await;
        let told = computer.folder.join("told");
        let told = || std::fs::read_to_string(&told).unwrap_or_default();

        // Nobody chose that computer, so nothing even starts.
        phone.app.notified("1", "Chat", "Anna", "too early").await;
        assert!(!phone.app.sends_notifications().await.unwrap());
        let (app, id) = (phone.app.clone(), there.clone());
        let asking = tokio::spawn(async move { app.ask_notifications(&id).await });
        let asked = phone.answer(yes()).await;
        assert!(matches!(asked.ask, Ask::Notifications));
        assert!(asking.await.unwrap().unwrap());
        assert!(phone.app.sends_notifications().await.unwrap());

        // Only the latest of one, and not twenty at once.
        phone.app.notified("1", "Chat", "Anna", "hel").await;
        phone.app.notified("1", "Chat", "Anna", "hello").await;
        phone.app.notified("2", "Mail", "", "news").await;
        while told().lines().count() < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(told(), "phone, Chat: Anna / hello\nphone, Mail / news\n");
        for number in 0..5 {
            let key = number.to_string();
            phone.app.notified(&key, "Chat", &key, "x").await;
        }
        while told().lines().count() < 5 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let now = told();
        assert!(
            now.ends_with("phone, Chat: 3 / x\nphone, Chat: 4 / x\nphone / 3 more notifications\n"),
            "{now}"
        );
        for side in [&computer, &phone] {
            let now = side.app.overview();
            assert!(
                now.questions.is_empty() && now.sessions.iter().all(|it| it.kind == Kind::Pair)
            );
        }

        phone.app.notified("9", "Chat", "Anna", "secret").await;
        phone.app.stop_notifications(&there).await.unwrap();
        phone.app.ask_notifications("nobody").await.unwrap_err();
        computer
            .app
            .deny(&known, Permission::Notifications)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(told(), now);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_for_media_need_a_permission_and_move_no_pointer() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let allowed = [Permission::Files, Permission::Media];
        let (known, there) = pair(&mut computer, &mut phone, &allowed).await;

        let refused = phone.app.open_pointer(&there).await.unwrap();
        match phone.over(&refused).await.state {
            State::Failed { error } => assert_eq!(error.code, Code::NotAllowed),
            state => panic!("{state:?}"),
        }
        let remote = phone.app.open_media(&there).await.unwrap();
        phone.running(&remote).await;
        let moved = Action::Move { x: 1, y: 1 };
        assert!(phone.app.act(&remote, moved).is_err());
        let keys = [MediaKey::PlayPause, MediaKey::Louder, MediaKey::Louder];
        for key in keys {
            phone.app.press_media(&remote, key).unwrap();
        }
        computer.did(&keys.map(|key| Action::Media { key })).await;
        let here = computer.app.overview();
        assert!(here.questions.is_empty());
        assert!(here.sessions.iter().all(|it| it.kind == Kind::Pair));

        computer.app.deny(&known, Permission::Media).await.unwrap();
        assert_eq!(phone.over(&remote).await.end, Some(End::Revoked));
        assert!(phone.app.press_media(&remote, MediaKey::Mute).is_err());
        let past = phone.app.history().await.unwrap();
        assert!(past.iter().all(|it| it.kind != Kind::Media));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pointer_is_asked_about_answers_no_question_and_can_be_stopped() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        if !computer.app.this_device().await.unwrap().can_host {
            // On GitHub, tests on Windows run as Administrator.
            return;
        }
        let allowed = [Permission::Control];
        let (known, there) = pair(&mut computer, &mut phone, &allowed).await;
        let opened = phone.app.open_pointer(&there).await.unwrap();
        let question = computer.question().await;
        assert!(question.sheet().careful);
        assert!(phone.app.act(&opened, Action::Move { x: 1, y: 1 }).is_err());
        computer.yes().await;
        phone.running(&opened).await;

        let button = Button::Left;
        let typed = Action::Type { text: "ü".into() };
        let all = [
            Action::Move { x: -3, y: 4 },
            Action::Press { button },
            Action::Release { button },
            typed.clone(),
        ];
        for action in all.clone() {
            phone.app.act(&opened, action).unwrap();
        }
        computer.did(&all).await;

        // Whoever has the pointer cannot give itself more.
        let app = computer.app.clone();
        let asking = tokio::spawn(async move { app.ask_permissions(&known, vec![]).await });
        let question = computer.question().await;
        phone.session(&opened, |it| it.paused).await;
        phone.app.act(&opened, typed.clone()).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let no = Answer::default();
        computer.app.answer(&question.id, no).unwrap();
        assert!(!asking.await.unwrap().unwrap());
        phone.session(&opened, |it| !it.paused).await;
        computer.did(&[]).await;

        // What ends terminals ends this, and it starts again only with a yes.
        phone.app.act(&opened, Action::Press { button }).unwrap();
        computer.did(&[Action::Press { button }]).await;
        computer.app.stop_terminals().await.unwrap();
        assert_eq!(phone.over(&opened).await.end, Some(End::Stopped));
        computer.did(&[Action::Release { button }]).await;
        // One at a time.
        while computer.app.is_busy() {
            computer.news().await;
        }
        let again = phone.app.open_pointer(&there).await.unwrap();
        computer.answer(Answer::default()).await;
        assert_eq!(phone.over(&again).await.state, State::Declined);
        computer.did(&[]).await;
        let past = computer.app.history().await.unwrap();
        assert!(past.iter().any(|it| it.kind == Kind::HostedPointer));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clipboard_is_shared_only_if_both_sides_want_it() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let allowed = [Permission::Clipboard];
        let (known, there) = pair(&mut computer, &mut phone, &allowed).await;
        let on = |side: &Side| std::fs::read_to_string(side.folder.join("clipboard")).ok();

        // Not without a yes here, and not without one there, although the phone
        // may send text. Nobody is asked about it either.
        copy(&phone, &["nobody wanted it"]).await;
        for yes in [false, true] {
            let question = share_clipboard(&mut phone, &there, yes).await;
            assert!(matches!(question.ask, Ask::SharedClipboard { .. }));
            assert!(question.sheet().careful);
            copy(&phone, &["one wanted it"]).await;
        }
        assert_eq!(on(&computer), None);
        assert!(computer.app.overview().questions.is_empty());

        // Then both ways, and without a question.
        share_clipboard(&mut computer, &known, true).await;
        let many = ["first", "second", "third", "fourth", "correct horse"];
        copy(&phone, &many).await;
        assert_eq!(on(&computer).as_deref(), Some("correct horse"));
        copy(&computer, &["battery staple"]).await;
        assert_eq!(on(&phone).as_deref(), Some("battery staple"));
        for side in [&computer, &phone] {
            let past = side.app.history().await.unwrap();
            // Other tests write there too, so only the text counts.
            assert!(!format!("{past:?}").contains("horse"), "{past:?}");
            let all = format!("{:?}", side.app.overview());
            assert!(!all.contains("Clipboard"), "{all}");
        }

        // Turned off on one side, nothing goes in either direction, and what
        // somebody sends is asked about again.
        let stopping = computer.app.stop_sharing_clipboard(&known);
        stopping.await.unwrap();
        copy(&phone, &["too late"]).await;
        copy(&computer, &["too late"]).await;
        assert_eq!(on(&computer).as_deref(), Some("correct horse"));
        assert_eq!(on(&phone).as_deref(), Some("battery staple"));
        let sent = phone.app.send_clipboard(&there, "asked".into());
        let sent = sent.await.unwrap();
        assert!(matches!(computer.yes().await.ask, Ask::Clipboard { .. }));
        assert_eq!(phone.over(&sent).await.state, State::Done);
        assert_eq!(on(&computer).as_deref(), Some("asked"));

        // Taking the permission away takes this away too.
        phone.app.deny(&there, Permission::Clipboard).await.unwrap();
        assert!(!phone.app.shares_clipboard().await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paired_devices_send_chat_and_share_ports() {
    within(async {
        let server = switchboard().await;
        let moved: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let log = Arc::clone(&moved);
        // As on Android, where the system decides about the name.
        let deliver: Deliver = Arc::new(move |path| {
            log.lock().unwrap().push(path.to_path_buf());
            Ok("photo (7).jpg".into())
        });
        let mut computer = Side::with(&server, "computer", Some(deliver)).await;
        let mut phone = Side::new(&server, "phone").await;
        let allowed = [Permission::Files, Permission::Ports, Permission::Chat];
        let (known, there) = pair(&mut computer, &mut phone, &allowed).await;

        let picked = phone.pick("photo.jpg", b"picture").await;
        let sending = phone.app.send(&[picked], &device(&there), 1).await.unwrap();
        phone
            .session(&sending, |it| it.state == State::Asking)
            .await;
        let question = computer.yes().await;
        assert_eq!(question.peer.unwrap().name, "phone");
        assert_eq!(phone.over(&sending).await.state, State::Done);
        let receiving = question.session.unwrap();
        let received = computer.over(&receiving).await;
        assert_eq!(received.saved, ["photo (7).jpg"]);
        assert_eq!(moved.lock().unwrap().len(), 1);

        // Another name shows at once, also where it is over already.
        computer.app.rename_device(&known, "Mine").await.unwrap();
        let named = computer.session(&receiving, |it| it.peer.as_ref().unwrap().name == "Mine");
        assert_eq!(named.await.state, State::Done);

        // The other direction was not allowed.
        let picked = computer.pick("b.txt", b"no").await;
        let (picked, to) = ([picked], device(&known));
        let refused = computer.app.send(&picked, &to, 1).await.unwrap();
        match computer.over(&refused).await.state {
            State::Failed { error } => assert_eq!(error.code, Code::NotAllowed),
            state => panic!("{state:?}"),
        }
        let again = computer.app.retry(&refused).await.unwrap();
        computer.over(&again).await;

        let chat = phone.app.chat(&device(&there)).await.unwrap();
        assert!(phone.app.say(&chat, "too early").is_err());
        let hosted = computer.yes().await.session.unwrap();
        phone.running(&chat).await;
        phone.app.say(&chat, "hello\n\nthere").unwrap();
        while computer.app.messages(&hosted).unwrap().len() < 2 {
            computer.events.recv().await.unwrap();
        }
        let messages = computer.app.messages(&hosted).unwrap();
        let texts: Vec<_> = messages.iter().map(|it| (it.mine, &*it.text)).collect();
        assert_eq!(texts, [(false, "hello"), (false, "there")]);
        computer.app.stop(&hosted).await.unwrap();
        assert_eq!(computer.over(&hosted).await.state, State::Stopped);
        assert_eq!(phone.over(&chat).await.state, State::Done);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let serving = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            stream.write_all(b"served").await.unwrap();
        });
        let share = SharePort {
            port,
            protocol: ForwardProtocol::Tcp,
            name: "My site".into(),
            to: device(&known),
            uses: 1,
        };
        let sharing = computer.app.share_port(share).await.unwrap();
        computer.running(&sharing).await;
        let view = phone.app.look(&there).await.unwrap();
        assert_eq!(view.permissions, allowed);
        assert_eq!(view.ports[0].name, "My site");
        let unnamed = SharePort {
            port: 9,
            protocol: ForwardProtocol::Tcp,
            name: String::new(),
            to: device(&known),
            uses: 1,
        };
        let sharing_unnamed = computer.app.share_port(unnamed).await.unwrap();
        computer.running(&sharing_unnamed).await;
        let both = phone.app.look(&there).await.unwrap().ports;
        let other = both.iter().find(|it| it.port == 9).unwrap();
        assert_eq!(other.name, "", "the number is no name");
        computer.app.stop(&sharing_unnamed).await.unwrap();
        let shared = view.ports[0].clone();
        let using = phone.app.use_port(&there, shared, None).await.unwrap();
        // Until the other device agreed, the page could have made it up.
        assert!(phone.app.save_port(&using, "Early").await.is_err());
        // The connection may be there a moment before the port is.
        let is_open = |it: &Session| it.port.as_ref().is_some_and(|it| it.local_port.is_some());
        let open = phone.session(&using, is_open).await.port.unwrap();
        let local = ("127.0.0.1", open.local_port.unwrap());
        let mut stream = tokio::net::TcpStream::connect(local).await.unwrap();
        let mut seen = [0; 6];
        stream.read_exact(&mut seen).await.unwrap();
        assert_eq!(&seen, b"served");
        serving.await.unwrap();
        computer.session(&sharing, |it| it.streams == 1).await;
        // Both sides say how much went through, a moment later.
        let moved = |it: &Session| it.traffic == 6;
        computer.session(&sharing, moved).await;
        phone.session(&using, moved).await;

        // One click opens it the next time, at the same address.
        let app = phone.app.clone();
        assert!(app.save_port(&using, "\u{202e}").await.is_err());
        assert!(app.save_port(&chat, "Chat").await.is_err());
        app.save_port(&using, "Old name").await.unwrap();
        app.save_port(&using, "Jellyfin").await.unwrap();
        let saved = app.settings().saved_ports;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Jellyfin");
        assert_eq!(app.open_saved(&saved[0].id).await.unwrap(), using);
        app.stop(&using).await.unwrap();
        phone.over(&using).await;
        let using = app.open_saved(&saved[0].id).await.unwrap();
        let at = phone.session(&using, is_open).await.port.unwrap();
        assert_eq!(at.local_port, open.local_port);
        // Taking the permission away ends both sides.
        let ports = Permission::Ports;
        computer.app.deny(&known, ports).await.unwrap();
        assert!(computer.over(&sharing).await.state.is_over());
        assert!(phone.over(&using).await.state.is_over());
        // A name gives no access.
        let refused = app.open_saved(&saved[0].id).await.unwrap();
        let refused = phone.over(&refused).await;
        assert!(matches!(refused.state, State::Failed { .. }), "{refused:?}");
        let removing = tokio::spawn({
            let (app, there) = (app.clone(), there.clone());
            async move { app.ask_remove(&there).await }
        });
        phone.yes().await;
        assert!(removing.await.unwrap().unwrap());
        assert!(app.settings().saved_ports.is_empty());
        assert!(app.open_saved(&saved[0].id).await.is_err());

        let share = SharePort {
            port,
            protocol: ForwardProtocol::Tcp,
            name: String::new(),
            to: device(&known),
            uses: 1,
        };
        let error = computer.app.share_port(share).await.unwrap_err();
        assert_eq!(error.code, Code::NeedsPermission);

        let past = computer.app.history().await.unwrap();
        // With the name that it had at that time.
        for (kind, name) in [
            (Kind::Receive, "phone"),
            (Kind::Chat, "Mine"),
            (Kind::SharePort, "Mine"),
        ] {
            let found = past.iter().any(|it| it.kind == kind && it.device == name);
            assert!(found, "{kind:?}: {past:?}");
        }

        // Removing asks first.
        let (app, id) = (computer.app.clone(), known.clone());
        let removing = tokio::spawn(async move { app.ask_remove(&id).await });
        let question = computer.yes().await;
        assert_eq!(question.ask, Ask::Remove);
        assert!(removing.await.unwrap().unwrap());
        assert!(computer.app.list_devices().await.unwrap().is_empty());
        let gone = computer.app.chat(&device(&known)).await.unwrap_err();
        assert_eq!(gone.code, Code::Removed);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_with_a_code_is_asked_about() {
    within(async {
        let server = switchboard().await;
        let mut host = Side::new(&server, "host").await;
        let mut guest = Side::new(&server, "guest").await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let share = SharePort {
            port: listener.local_addr().unwrap().port(),
            protocol: ForwardProtocol::Tcp,
            name: String::new(),
            to: Target::Code,
            uses: 2,
        };
        let sharing = host.app.share_port(share).await.unwrap();
        let code = host.code(&sharing).await;
        for _ in 0..2 {
            let using = guest.app.open_code(&code).unwrap();
            let question = guest.yes().await;
            assert!(matches!(question.ask, Ask::Port { .. }));
            let port = guest.running(&using).await.port.unwrap();
            assert!(port.local_port.is_some());
            host.running(&sharing).await;
            guest.app.stop(&using).await.unwrap();
            assert_eq!(guest.over(&using).await.state, State::Stopped);
            host.session(&sharing, |it| it.state != State::Running)
                .await;
        }
        assert_eq!(host.over(&sharing).await.state, State::Done);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_is_asked_about_and_can_be_watched_and_stopped() {
    within(async {
        let server = switchboard().await;
        let mut computer = Side::new(&server, "computer").await;
        let mut phone = Side::new(&server, "phone").await;
        let here = computer.app.this_device().await.unwrap();
        if !here.can_host {
            // On GitHub, tests on Windows run as Administrator.
            let refused = computer.app.ask_hosting().await.unwrap_err();
            assert_eq!(refused.code, Code::CannotHost);
            return;
        }
        let (known, there) = pair(&mut computer, &mut phone, &[Permission::Terminal]).await;
        let app = computer.app.clone();
        let hosting = tokio::spawn(async move { app.ask_hosting().await });
        let question = computer.question().await;
        assert!(matches!(question.ask, Ask::Hosting { .. }));
        assert_eq!(
            computer.app.ask_hosting().await.unwrap_err().code,
            Code::Busy
        );
        computer.yes().await;
        assert!(hosting.await.unwrap().unwrap());

        let seen: Arc<Mutex<String>> = Arc::default();
        for unattended in [false, true] {
            if unattended {
                let (app, id) = (computer.app.clone(), known.clone());
                let asking = tokio::spawn(async move { app.ask_unattended(&id, 1).await });
                computer.yes().await;
                assert!(asking.await.unwrap().unwrap());
            }
            seen.lock().unwrap().clear();
            let shown = Arc::clone(&seen);
            let screen: Screen = Box::new(move |text| shown.lock().unwrap().push_str(&text));
            let opened = phone.app.open_terminal(&there, 100, 30, screen).await;
            let opened = opened.unwrap();
            if !unattended {
                let question = computer.yes().await;
                assert!(matches!(
                    question.ask,
                    Ask::Terminal {
                        unlocked: false,
                        ..
                    }
                ));
            }
            phone.running(&opened).await;
            phone.app.resize(&opened, 120, 40).unwrap();
            let typed = match cfg!(windows) {
                true => "echo punch$(1+1)works\r",
                false => "echo punch$((1+1))works\r",
            };
            phone.app.type_keys(&opened, typed).unwrap();
            while !seen.lock().unwrap().contains("punch2works") {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(computer.app.watched().contains("punch2works"));
            let sessions = computer.app.overview().sessions.into_iter();
            let mut hosted =
                sessions.filter(|it| it.kind == Kind::HostedTerminal && !it.state.is_over());
            let hosted = hosted.next().expect("the computer shows it").id;
            // The first one is stopped here, the other one there.
            if unattended {
                phone.app.stop(&opened).await.unwrap();
                assert_eq!(phone.over(&opened).await.state, State::Stopped);
                assert_eq!(computer.over(&hosted).await.end, Some(End::Left));
            } else {
                computer.app.stop(&hosted).await.unwrap();
                assert_eq!(computer.over(&hosted).await.state, State::Stopped);
                let ended = phone.over(&opened).await;
                assert_eq!((ended.state, ended.end), (State::Done, Some(End::Stopped)));
            }
        }
        let past = computer.app.history().await.unwrap();
        let terminals = past.iter().filter(|it| it.kind == Kind::HostedTerminal);
        let terminals: Vec<_> = terminals.map(|it| it.unattended).collect();
        assert_eq!(terminals, [true, false]);
    })
    .await;
}

/// Pages call these from any thread.
#[test]
fn everything_can_run_in_the_background() {
    fn send<T: Send>(_: impl Fn(App) -> T) {}
    send(|app| async move { app.check_network().await });
    send(|app| async move { app.start().await });
    send(|app| async move { app.look("x").await });
    send(|app| async move { app.ask_permissions("x", vec![]).await });
    send(|app| async move { app.services().await });
    send(|app| async move { app.history().await });
}

#[tokio::test]
async fn services_are_listed_by_port() {
    setup();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let folder = std::env::temp_dir().join(format!("punch-app-{}", uuid::Uuid::new_v4()));
    let app = App::new(Options {
        home: Some(folder.clone()),
        ..Options::default()
    });
    let found = app.unwrap().services().await.unwrap();
    let own = found.iter().find(|it| it.port == port);
    assert!(own.is_some_and(|it| !it.program.is_empty()), "{found:?}");
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test(flavor = "multi_thread")]
async fn less_protection_needs_a_person() {
    within(async {
        let mut side = Side::new("ws://127.0.0.1:1", "computer").await;
        let direct = |on| Change {
            direct_only: Some(on),
            ..Change::default()
        };
        // More protection needs nobody.
        assert!(side.app.change_settings(direct(true)).await.unwrap());
        assert!(side.app.set_terminal_limits(5, 30).await.unwrap());

        let app = side.app.clone();
        let no = side.answer(Answer::default());
        let (changed, _) = tokio::join!(app.change_settings(direct(false)), no);
        assert!(!changed.unwrap());
        assert!(app.settings().direct_only);

        let (changed, question) = tokio::join!(app.set_terminal_limits(5, 480), side.yes());
        assert!(changed.unwrap());
        assert!(matches!(
            question.ask,
            Ask::Limits {
                max_minutes: 480,
                ..
            }
        ));
        assert_eq!(app.this_device().await.unwrap().max_minutes, 480);

        // Lowered while the question was open: the lower limit stays.
        let (changed, _) = tokio::join!(app.set_terminal_limits(5, 600), async {
            side.question().await;
            assert!(app.set_terminal_limits(5, 20).await.unwrap());
            side.yes().await
        });
        assert_eq!(changed.unwrap_err().code, Code::Busy);
        assert_eq!(app.this_device().await.unwrap().max_minutes, 20);

        let other = Change {
            server: Some("wss://elsewhere.example".into()),
            ..Change::default()
        };
        // The question did not say that this also allows relays, because they
        // were allowed when it was asked.
        app.change_settings(direct(true)).await.unwrap();
        let asking = app.change_settings(direct(false));
        let (changed, _) = tokio::join!(asking, side.yes());
        assert!(changed.unwrap());
        let both = Change {
            direct_only: Some(false),
            ..other.clone()
        };
        let (changed, _) = tokio::join!(app.change_settings(both), async {
            side.question().await;
            app.change_settings(direct(true)).await.unwrap();
            side.yes().await
        });
        assert_eq!(changed.unwrap_err().code, Code::Busy);
        assert!(app.settings().direct_only);
        assert_ne!(app.settings().server, "wss://elsewhere.example");
        let (changed, question) = tokio::join!(app.change_settings(other), side.yes());
        assert!(changed.unwrap());
        assert!(question.sheet().lines[0].contains("wss://elsewhere.example"));
        assert_eq!(app.settings().server, "wss://elsewhere.example");
    })
    .await;
}

#[tokio::test]
async fn files_that_could_not_be_saved_are_tried_again() {
    let taken = Arc::new(Mutex::new(vec![]));
    let list = Arc::clone(&taken);
    let deliver: Deliver = Arc::new(move |path| {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        list.lock().unwrap().push(name.clone());
        std::fs::remove_file(path)?;
        Ok(name)
    });
    let side = Side::with("ws://127.0.0.1:1", "phone", Some(deliver)).await;
    let folder = side.folder.join("downloads");
    std::fs::create_dir(&folder).unwrap();
    for name in ["photo.jpg", "film.mp4.0123.punch_partial"] {
        std::fs::write(folder.join(name), b"data").unwrap();
    }
    // What is left of one that was delivered already.
    std::fs::create_dir(folder.join("1.punch_done")).unwrap();
    std::fs::write(folder.join("1.punch_done/half.jpg"), b"data").unwrap();
    let mut late = side.app.late();
    side.app.start().await.unwrap();
    // Nothing waits for it, because a large folder takes a while. But a person is
    // told in the end.
    within(late.changed()).await.unwrap();
    assert_eq!(*late.borrow(), ["photo.jpg"]);
    assert_eq!(*taken.lock().unwrap(), ["photo.jpg"]);
    assert!(!folder.join("1.punch_done").exists());
    std::fs::write(folder.join("later.jpg"), b"data").unwrap();
    side.app.start().await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(taken.lock().unwrap().len(), 1);
}

/// Sends a picture at once, and remembers what it should do.
#[derive(Default)]
struct Phone {
    done: Mutex<Vec<Wish>>,
    shown: Mutex<Option<Shown>>,
    refuses: std::sync::atomic::AtomicBool,
}

impl Display for Phone {
    fn start(&self, who: &str, screen: Shown) -> anyhow::Result<()> {
        assert_eq!(who, "computer");
        let refuses = self.refuses.load(SeqCst);
        anyhow::ensure!(!refuses, "the person said no to Android");
        let picture = Picture {
            is_whole: true,
            width: 720,
            height: 1600,
            data: vec![1; 1000],
        };
        screen.pictures.blocking_send(picture)?;
        screen.sounds.blocking_send(vec![3; 100])?;
        *self.shown.lock().unwrap() = Some(screen);
        Ok(())
    }

    fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
        if matches!(wish, Wish::Input(_)) {
            self.done.lock().unwrap().push(wish.clone());
        }
        Ok(())
    }

    fn touches(&self) -> bool {
        true
    }

    fn types(&self) -> bool {
        true
    }

    fn stop(&self) {
        self.shown.lock().unwrap().take();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_is_seen_and_used_only_after_a_yes_each_time() {
    within(async {
        let server = switchboard().await;
        let screen = Arc::new(Phone::default());
        let mut computer = Side::new(&server, "computer").await;
        let options = Options {
            screen: Some(screen.clone()),
            ..Options::default()
        };
        let mut phone = Side::with_options(&server, "phone", options).await;
        let allowed = [Permission::Phone];
        let (known, there) = pair(&mut phone, &mut computer, &allowed).await;
        let open = || {
            let seen = Arc::<Mutex<Vec<Picture>>>::default();
            let shown = seen.clone();
            let show = move |it| {
                shown.lock().unwrap().push(it);
                std::future::ready(())
            };
            (seen, show)
        };

        let (seen, show) = open();
        let (played, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let play = move |it| played.send(it).unwrap();
        let id = computer.app.open_phone(&there, show, play).await.unwrap();
        let question = phone.question().await;
        assert!(question.sheet().careful);
        let touch = |phase| Input::Touch { phase, x: 9, y: 9 };
        let act = |it: Input| computer.app.use_phone(&id, Hand::Act(it));
        assert!(act(touch(Phase::Down)).is_err() && seen.lock().unwrap().is_empty());
        phone.yes().await;
        while seen.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(heard.recv().await, Some(vec![3; 100]));
        for phase in [Phase::Down, Phase::Up] {
            act(touch(phase)).unwrap();
        }
        while screen.done.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        phone.app.deny(&known, Permission::Phone).await.unwrap();
        assert_eq!(computer.over(&id).await.end, Some(End::Revoked));
        while screen.shown.lock().unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        // Yes to Punch, and no to Android
        let allow = phone.app.clone();
        let asking = tokio::spawn(async move { allow.ask_permissions(&known, vec![]).await });
        phone
            .answer(Answer {
                yes: true,
                permissions: Some(vec![Permission::Phone]),
                ..Answer::default()
            })
            .await;
        assert!(asking.await.unwrap().unwrap());
        screen.refuses.store(true, SeqCst);
        let (seen, show) = open();
        let again = computer.app.open_phone(&there, show, |_| ()).await.unwrap();
        phone.yes().await;
        assert_eq!(computer.over(&again).await.state, State::Declined);
        assert!(seen.lock().unwrap().is_empty());
    })
    .await;
}

/// Films as long as somebody wants it, and remembers what was asked of it.
#[derive(Default)]
struct Camera {
    runs: Arc<std::sync::atomic::AtomicBool>,
    asked: Mutex<Vec<String>>,
    refuses: bool,
}

impl Filming for Camera {
    fn start(&self, film: Film) -> anyhow::Result<bool> {
        self.asked.lock().unwrap().push("start".into());
        anyhow::ensure!(!self.refuses, "the person said no to Android");
        self.runs.store(true, SeqCst);
        let runs = self.runs.clone();
        std::thread::spawn(move || {
            // All of it: what is gone counts as the end.
            let film = film;
            for number in 0i64.. {
                if !runs.load(SeqCst) {
                    return;
                }
                let taken = |data| Taken {
                    is_whole: true,
                    time: 5_000_000 + number * 33_000,
                    data,
                };
                let _ = film.sounds.try_send(taken(vec![3; 100]));
                let _ = film.pictures.blocking_send(taken(vec![1; 3000]));
                std::thread::sleep(Duration::from_millis(33));
            }
        });
        Ok(true)
    }

    fn fit(&self, width: u32, height: u32) -> anyhow::Result<()> {
        let size = format!("{width}x{height}");
        self.asked.lock().unwrap().push(size);
        Ok(())
    }

    fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
        let bits = matches!(wish, Wish::Bits(1..));
        let wish = if bits { "bits" } else { "other" };
        self.asked.lock().unwrap().push(wish.into());
        Ok(())
    }

    fn stop(&self) {
        self.runs.store(false, SeqCst);
    }
}

/// A phone and a TV near it, which it has found.
async fn near_a_tv(mood: Mood, camera: Camera) -> (Side, Fake, Arc<Camera>) {
    let camera = Arc::new(camera);
    let options = Options {
        film: Some(camera.clone()),
        ..Options::default()
    };
    let phone = Side::with_options("ws://127.0.0.1:1", "phone", options).await;
    let tv = Fake::start(mood, 0).await;
    let file = phone.folder.join("home").join("test-tv");
    std::fs::write(file, tv.address.to_string()).unwrap();
    let found = phone.app.find_tvs().await;
    let found = found.iter().find(|it| it.id == "test").unwrap();
    assert_eq!((found.name.as_str(), &found.through), ("Test TV", &None));
    (phone, tv, camera)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tv_shows_this_phone_after_a_yes_until_somebody_ends_it() {
    within(async {
        let (mut phone, mut tv, camera) = near_a_tv(Mood::Good, Camera::default()).await;
        assert!(phone.app.show_on_tv("other").is_ok());
        let id = loop {
            // Until the one that does not exist is over
            match phone.app.show_on_tv("test") {
                Ok(id) => break id,
                Err(error) => assert_eq!(error.code, Code::Busy),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let question = phone.question().await;
        let real =
            matches!(&question.ask, Ask::Tv { name, is_real: false, .. } if name == "Test TV");
        assert!(real && question.sheet().careful);
        assert!(camera.asked.lock().unwrap().is_empty());
        let again = phone.app.show_on_tv("test").unwrap_err();
        assert_eq!(again.code, Code::Busy);
        phone.yes().await;
        let runs = |it: &Session| it.state == State::Running;
        let session = phone.session(&id, runs).await;
        assert_eq!(
            (session.kind, session.guest.as_deref()),
            (Kind::Tv, Some("Test TV"))
        );
        let (mut pictures, mut sounds) = (0, 0);
        while pictures < 20 || sounds < 20 {
            let it = tv.shown.recv().await.unwrap();
            let (count, data) = match it.is_sound {
                true => (&mut sounds, vec![3; 100]),
                false => (&mut pictures, vec![1; 3000]),
            };
            assert!(it.data == data);
            *count += 1;
        }
        let asked = camera.asked.lock().unwrap().clone();
        assert_eq!(asked[..2], ["start", "1280x720"]);
        assert!(asked.contains(&"bits".to_string()), "{asked:?}");
        assert!(asked.len() < 8, "{asked:?}");
        phone.app.stop(&id).await.unwrap();
        let over = phone.over(&id).await;
        assert_eq!(over.state, State::Stopped);
        assert!(!camera.runs.load(SeqCst), "it still films");
        while tv.said.recv().await.unwrap() != "STOP" {}
        let past = phone.app.history().await.unwrap();
        assert_eq!(
            (past[0].kind, past[0].guest.as_str()),
            (Kind::Tv, "Test TV")
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tv_or_android_can_end_it() {
    within(async {
        let (mut phone, _tv, camera) = near_a_tv(Mood::Ends(5), Camera::default()).await;
        let id = phone.app.show_on_tv("test").unwrap();
        phone.yes().await;
        assert_eq!(phone.over(&id).await.state, State::Done);
        assert!(!camera.runs.load(SeqCst));

        let refuses = Camera {
            refuses: true,
            ..Camera::default()
        };
        let (mut phone, mut tv, _) = near_a_tv(Mood::Good, refuses).await;
        let id = phone.app.show_on_tv("test").unwrap();
        phone.yes().await;
        assert_eq!(phone.over(&id).await.state, State::Declined);
        while let Some(said) = tv.said.recv().await {
            assert!(said != "LAUNCH" && said != "OFFER", "{said}");
        }
    })
    .await;
}
