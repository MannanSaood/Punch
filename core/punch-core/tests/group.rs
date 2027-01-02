//! Several people use one code at the same time.

mod common;
use common::{setup, switchboard};

use punch_core::group::{GroupGuest, GroupHost, Person, Visit, Way, CODE_LIFETIME};
use punch_core::opened::{self, Opened};
use punch_core::transfer::{Prepared, Source};
use punch_core::{FailureKind, OperationContext};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::task::JoinHandle;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("punch-group-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn within<T>(work: impl std::future::Future<Output = T>) -> T {
    let limit = Duration::from_secs(80);
    tokio::time::timeout(limit, work).await.expect("timed out")
}

async fn host(server: &str, way: Way) -> GroupHost {
    setup();
    let context = OperationContext::default();
    let opening = GroupHost::open(server, way, "Studio", CODE_LIFETIME, &context);
    opening.await.unwrap()
}

async fn guest(server: &str, code: &str) -> GroupGuest {
    let context = OperationContext::default();
    match opened::open(server, code, context).await.unwrap() {
        Opened::Group(guest) => {
            assert_eq!(guest.host(), "Studio");
            guest
        }
        other => panic!("{other:?}"),
    }
}

async fn file(folder: &Path, name: &str, content: &str) -> Prepared {
    let path = folder.join(name);
    std::fs::write(&path, content).unwrap();
    let sources = vec![Source::open(&path).await.unwrap()];
    Prepared::new(sources, &OperationContext::default())
        .await
        .unwrap()
}

/// Both sides of somebody who enters the code.
async fn meet(server: &str, host: &mut GroupHost) -> (Visit, JoinHandle<anyhow::Result<Person>>) {
    let code = host.code().reveal().to_string();
    let guest = guest(server, &code).await;
    // The two have to talk at the same time.
    let visit = tokio::spawn(guest.meet());
    let arrival = host.next().await.unwrap().expect("the code still works");
    let person = tokio::spawn(arrival.meet(OperationContext::default()));
    (visit.await.unwrap().unwrap(), person)
}

fn kind(error: &anyhow::Error) -> Option<FailureKind> {
    Some(error.downcast_ref::<punch_core::Failure>()?.kind)
}

#[tokio::test(flavor = "multi_thread")]
async fn files_of_several_people_are_collected_at_the_same_time() {
    within(async {
        let server = switchboard().await;
        let folder = Folder::new();
        let mut host = host(&server, Way::Collect).await;

        // Everybody is there before the first one has said anything.
        let mut guests = vec![];
        for _ in 0..3 {
            guests.push(meet(&server, &mut host).await);
        }
        // The last one who came is the first to be done.
        for (index, (visit, meeting)) in guests.into_iter().enumerate().rev() {
            let (name, text) = (format!("Guest {index}"), format!("text {index}"));
            let files = file(&folder.0, "notes.txt", &text).await;
            let words = visit.words().to_vec();
            let sending = tokio::spawn(async move { visit.send(&name, &files).await });
            let person = meeting.await.unwrap().unwrap();
            assert_eq!(person.name(), format!("Guest {index}"));
            assert_eq!(person.words(), words);
            assert_eq!(person.files()[0].filename, "notes.txt");
            if index == 1 {
                person.decline().await;
                let error = sending.await.unwrap().unwrap_err();
                assert_eq!(kind(&error), Some(FailureKind::Declined), "{error:?}");
                continue;
            }
            let place = folder.0.join(format!("for {index}"));
            std::fs::create_dir(&place).unwrap();
            let saved = person.take(&place, &[0]).await.unwrap();
            sending.await.unwrap().unwrap();
            assert_eq!(std::fs::read_to_string(&saved[0]).unwrap(), text);
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_handed_out_only_to_those_who_were_let_in() {
    within(async {
        let server = switchboard().await;
        let folder = Folder::new();
        let files = file(&folder.0, "plan.txt", "the plan").await;
        let mut host = host(&server, Way::HandOut).await;
        for (name, let_in, wants) in [
            ("Ann", true, true),
            ("Bo", false, true),
            ("Cy", true, false),
        ] {
            let (visit, person) = meet(&server, &mut host).await;
            let asking = tokio::spawn(async move { visit.receive(name).await });
            let person = person.await.unwrap().unwrap();
            assert_eq!((person.name(), person.files().len()), (name, 0));
            if !let_in {
                person.decline().await;
                let Err(error) = asking.await.unwrap() else {
                    panic!("{name} was not let in");
                };
                assert_eq!(kind(&error), Some(FailureKind::Declined), "{error:?}");
                continue;
            }
            let getting = async {
                let gift = asking.await.unwrap().unwrap();
                assert_eq!(gift.files()[0].filename, "plan.txt");
                if !wants {
                    return gift.decline().await;
                }
                let place = folder.0.join(name);
                std::fs::create_dir(&place).unwrap();
                gift.accept(&place, &[0]).await.unwrap();
                let saved = std::fs::read_to_string(place.join("plan.txt"));
                assert_eq!(saved.unwrap(), "the plan");
            };
            let (given, ()) = tokio::join!(person.give(&files), getting);
            assert_eq!(given.is_ok(), wants, "{given:?}");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_for_a_group_ends_but_not_for_those_who_are_there() {
    within(async {
        let server = switchboard().await;
        let folder = Folder::new();
        setup();
        let context = OperationContext::default();
        let lifetime = Duration::from_secs(6);
        let opening = GroupHost::open(&server, Way::Collect, "Studio", lifetime, &context);
        let mut host = opening.await.unwrap();
        let code = host.code().reveal().to_string();
        let (visit, person) = meet(&server, &mut host).await;
        assert!(host.next().await.unwrap().is_none());
        drop(host);
        let late = opened::open(&server, &code, OperationContext::default()).await;
        assert!(late.is_err());

        let files = file(&folder.0, "notes.txt", "in time").await;
        let sending = tokio::spawn(async move { visit.send("Ann", &files).await });
        let person = person.await.unwrap().unwrap();
        let place = folder.0.join("Ann");
        std::fs::create_dir(&place).unwrap();
        person.take(&place, &[0]).await.unwrap();
        sending.await.unwrap().unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn guessing_ends_a_code_for_a_group() {
    within(async {
        let server = switchboard().await;
        let mut host = host(&server, Way::Collect).await;
        let code = host.code().reveal().to_string();
        let end = code.chars().last().unwrap();
        let wrong = format!(
            "{}{}",
            &code[..code.len() - end.len_utf8()],
            if end == 'A' { 'B' } else { 'A' }
        );
        for _ in 0..punch_core::rendezvous::MAX_WRONG_CODES {
            let opened = opened::open(&server, &wrong, OperationContext::default()).await;
            assert!(opened.is_err());
        }
        assert!(host.next().await.is_err());
    })
    .await;
}

/// Nobody is turned away for coming at the same moment as somebody else, and
/// whoever says nothing only holds them up for a while.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_can_enter_the_code_at_the_same_time() {
    within(async {
        let server = switchboard().await;
        let mut host = host(&server, Way::HandOut).await;
        let code = host.code().reveal().to_string();
        let guests = (0..6).map(|number| {
            let (server, code) = (server.clone(), code.clone());
            tokio::spawn(async move {
                let visit = guest(&server, &code).await.meet().await.unwrap();
                let words = visit.words().to_vec();
                let asked = visit.receive(&format!("Guest {number}")).await;
                let refused = asked.err().as_ref().and_then(kind);
                assert_eq!(refused, Some(FailureKind::Declined));
                words
            })
        });
        let guests: Vec<_> = guests.collect();
        let mut people = tokio::task::JoinSet::new();
        for _ in 0..6 {
            let arrival = host.next().await.unwrap().expect("the code still works");
            people.spawn(async move {
                let person = arrival.meet(OperationContext::default()).await.unwrap();
                let words = person.words().to_vec();
                person.decline().await;
                words
            });
        }
        let mut seen: Vec<_> = people.join_all().await;
        let mut shown = vec![];
        for guest in guests {
            shown.push(guest.await.unwrap());
        }
        seen.sort();
        shown.sort();
        assert_eq!(seen, shown);
    })
    .await;
}
