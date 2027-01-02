//! One code for several people, who each send files here or get the same ones.
//! Every one of them has a session of their own, and a question to the person
//! here comes before anything of theirs.

use crate::model::*;
use crate::work::{chosen, clear_rests, declined, left, log_choice, sources, Run};
use crate::{App, Code, Error, Files, Result};
use punch_core::devices::checked_name;
use punch_core::folder::name_for;
use punch_core::group::{Arrival, GroupGuest, GroupHost, Person, Way, CODE_LIFETIME, MOST_PEOPLE};
use punch_core::transfer::Prepared;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};

/// What everybody in a group shares.
#[derive(Clone)]
struct Group {
    id: String,
    /// What they get, if files are handed out.
    files: Option<Arc<Prepared>>,
    shown: Vec<FileInfo>,
    /// One question after the other, however many people come at once.
    turn: Arc<Mutex<()>>,
}

fn words(all: &[&'static str]) -> Vec<String> {
    all.iter().map(|it| it.to_string()).collect()
}

impl App {
    /// Make a code with which several people can send files to this device.
    pub fn collect(&self) -> String {
        self.gather(Way::Collect, Files::default())
    }

    /// Make a code with which several people can get these files.
    pub fn hand_out(&self, picked: &[String]) -> Result<String> {
        Ok(self.gather(Way::HandOut, self.take_picked(picked)?))
    }

    fn gather(&self, way: Way, files: Files) -> String {
        let kind = match way {
            Way::Collect => Kind::Collect,
            Way::HandOut => Kind::HandOut,
        };
        let shown: Vec<_> = files.iter().map(|(info, _)| info.clone()).collect();
        let given = shown.clone();
        let id = self.begin(kind, None, move |run| async move {
            let files = match way {
                Way::Collect => None,
                Way::HandOut => {
                    let preparing = Prepared::new(sources(&files)?, &run.context);
                    Some(Arc::new(run.context.cancellable(preparing).await?))
                }
            };
            let name = run.app.devices().await?.settings()?.name;
            let server = run.app.settings().server;
            let opening = GroupHost::open(&server, way, &name, CODE_LIFETIME, &run.context);
            let mut host = opening.await?;
            run.show_code(host.code().reveal().to_string(), MOST_PEOPLE as u32);
            let group = Group {
                id: run.id.clone(),
                files,
                shown: given,
                turn: Arc::default(),
            };
            while let Some(arrival) = run.context.cancellable(host.next()).await? {
                run.app.welcome(group.clone(), arrival);
            }
            Ok(())
        });
        self.update(&id, |it| (it.files, it.group) = (shown, Some(id.clone())));
        id
    }

    /// From now on, this one goes its own way, also if the code ends.
    fn welcome(&self, group: Group, arrival: Arrival) {
        let kind = match group.files {
            None => Kind::Receive,
            Some(_) => Kind::Send,
        };
        let (shown, its) = (group.shown.clone(), group.id.clone());
        let id = self.begin(kind, None, move |run| async move {
            // Before anything happens: it decides what is kept about them.
            run.update(|it| it.group = Some(group.id.clone()));
            run.state(State::Joining);
            let person = arrival.meet(run.context.clone()).await?;
            run.update(|it| {
                it.guest = Some(unquoted(person.name()));
                it.words = words(person.words());
            });
            match &group.files {
                None => run.take_from(&group, person).await,
                Some(files) => run.give_to(&group, person, files).await,
            }
        });
        self.update(&id, |it| (it.files, it.group) = (shown, Some(its)));
    }

    /// With a code for a group, and in the state [`State::Joining`]: say who is
    /// here. `picked` is what to send, and empty for somebody who gets files.
    pub fn join_group(&self, id: &str, name: &str, picked: &[String]) -> Result<()> {
        let name = checked_name(name).map_err(|_| {
            let message = "a name has 1 to 40 characters, and none that nobody can see";
            Error::new(Code::Other, message)
        })?;
        let session = self.session(id)?;
        if session.state != State::Joining || session.group.is_some() {
            return Err(Error::unknown());
        }
        let files = match session.kind {
            Kind::Send => self.take_picked(picked)?,
            _ => Files::default(),
        };
        let join = self.with_entry(id, |it| it.join.take()).flatten();
        let join = join.ok_or_else(Error::unknown)?;
        join.send((name, files)).map_err(|_| Error::unknown())
    }
}

impl Run {
    /// Wait until no other question of this group is open, and ask this one.
    async fn ask_in_turn(
        &self,
        group: &Group,
        person: &Person,
        ask: impl FnOnce() -> Ask,
    ) -> crate::Answered {
        let cancelled = self.context.cancellation_token();
        let _turn = tokio::select! {
            turn = group.turn.lock() => turn,
            () = person.gone() => return crate::Answered::Gone,
            () = cancelled.cancelled() => return crate::Answered::No,
        };
        let answered = self.ask(ask(), crate::OWN_QUESTION, person.gone()).await;
        // Nothing stays of somebody whom nobody here has answered.
        if !matches!(answered, crate::Answered::Gone) {
            self.met();
        }
        answered
    }

    async fn take_from(self, group: &Group, person: Person) -> anyhow::Result<()> {
        let files = person.files().to_vec();
        let shown: Vec<_> = files.iter().map(FileInfo::from).collect();
        self.update(|it| it.files = shown.clone());
        let name = name_for(person.name());
        let all = self.app.folder();
        let ask = || Ask::Files {
            files: shown,
            folder: Path::new(&self.app.saved_in())
                .join(free_name(&all, &name))
                .to_string_lossy()
                .into_owned(),
            existing: vec![],
            guest: Some(stranger(&person)),
        };
        let answered = self.ask_in_turn(group, &person, ask).await;
        let wanted = match answered {
            crate::Answered::Yes(answer) => chosen(answer, files.len()),
            crate::Answered::No => vec![],
            crate::Answered::Gone => return Err(left()),
        };
        if wanted.is_empty() {
            log_choice(&files, &wanted, &person.id(), &all.join(&name)).await?;
            person.decline().await;
            return Err(declined());
        }
        self.state(State::Running);
        let folder = new_folder(&all, &name).await?;
        if let Err(error) = log_choice(&files, &wanted, &person.id(), &folder).await {
            clear_rests(&folder).await;
            return Err(error);
        }
        let taken = person.take(&folder, &wanted).await;
        let still_there = clear_rests(&folder).await;
        if self.app.0.options.deliver.is_some() {
            // The folder as a whole goes to where the person finds it.
            let arrived = match still_there {
                true => vec![folder],
                false => vec![],
            };
            self.app.with_entry(&self.id, |it| it.arrived = arrived);
        }
        taken.map(drop)
    }

    async fn give_to(self, group: &Group, person: Person, files: &Prepared) -> anyhow::Result<()> {
        let ask = || Ask::LetIn {
            guest: stranger(&person),
            files: group.shown.len() as u32,
            bytes: group.shown.iter().map(|it| it.size).sum(),
        };
        match self.ask_in_turn(group, &person, ask).await {
            crate::Answered::Yes(_) => {}
            crate::Answered::No => {
                person.decline().await;
                return Err(declined());
            }
            crate::Answered::Gone => return Err(left()),
        }
        self.state(State::Asking);
        person.give(files).await
    }

    /// A code for a group was entered here.
    pub(crate) async fn join(self, guest: GroupGuest) -> anyhow::Result<()> {
        let (way, host) = (guest.way(), guest.host().to_string());
        let visit = guest.meet().await?;
        let (join, joined) = oneshot::channel();
        self.app.with_entry(&self.id, |it| it.join = Some(join));
        self.met();
        self.update(|it| {
            it.kind = match way {
                Way::Collect => Kind::Send,
                Way::HandOut => Kind::Receive,
            };
            it.guest = Some(unquoted(&host));
            it.words = words(visit.words());
            it.state = State::Joining;
        });
        let joining = async {
            tokio::select! {
                joined = joined => Ok(joined?),
                () = visit.gone() => Err(left()),
            }
        };
        let (name, files) = self.context.cancellable(joining).await?;
        if way == Way::Collect {
            self.state(State::Preparing);
            let shown = files.iter().map(|(info, _)| info.clone()).collect();
            self.update(|it| it.files = shown);
            let preparing = Prepared::new(sources(&files)?, &self.context);
            let files = self.context.cancellable(preparing).await?;
            self.state(State::Asking);
            return visit.send(&name, &files).await;
        }
        self.state(State::Asking);
        let gift = visit.receive(&name).await?;
        let files = gift.files().to_vec();
        self.update(|it| it.files = files.iter().map(FileInfo::from).collect());
        let folder = self.app.folder();
        let ask = self.files_question(&files, &folder);
        let answered = self.ask(ask, crate::OWN_QUESTION, gift.gone()).await;
        let wanted = match answered {
            crate::Answered::Yes(answer) => chosen(answer, files.len()),
            crate::Answered::No => vec![],
            crate::Answered::Gone => return Err(left()),
        };
        log_choice(&files, &wanted, &gift.sender_id(), &folder).await?;
        if wanted.is_empty() {
            gift.decline().await;
            return Err(declined());
        }
        self.state(State::Running);
        tokio::fs::create_dir_all(&folder).await?;
        gift.accept(&folder, &wanted).await.map(drop)
    }
}

fn stranger(person: &Person) -> Stranger {
    Stranger {
        name: unquoted(person.name()),
        words: words(person.words()),
    }
}

/// Names that people type are shown in quotation marks, and must not be able to
/// end them.
fn unquoted(name: &str) -> String {
    let marks = |it: char| {
        matches!(
            it,
            '"' | '\u{201c}'..='\u{201f}' | '\u{2033}' | '\u{2036}' | '\u{ab}' | '\u{bb}'
        ) || matches!(
            it,
            '\u{275d}' | '\u{275e}' | '\u{301d}'..='\u{301f}' | '\u{ff02}'
        )
    };
    name.replace(marks, "'")
}

fn numbered(name: &str) -> impl Iterator<Item = String> + '_ {
    (1..1000).map(move |number| match number {
        1 => name.to_string(),
        _ => format!("{name} ({number})"),
    })
}

/// What [`new_folder`] is most likely going to use.
fn free_name(place: &Path, name: &str) -> String {
    let free = numbered(name).find(|it| !place.join(it).exists());
    free.unwrap_or_else(|| name.to_string())
}

/// Always a new one: two people can type the same name.
async fn new_folder(place: &Path, name: &str) -> anyhow::Result<PathBuf> {
    tokio::fs::create_dir_all(place).await?;
    for name in numbered(name) {
        let folder = place.join(name);
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    anyhow::bail!("there are too many folders with this name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_end_its_own_quotation_marks() {
        let name = "Ann\u{201d} (paired phone \u{201c}Pixel";
        assert_eq!(unquoted(name), "Ann' (paired phone 'Pixel");
        assert_eq!(unquoted("Jo O\u{2019}Neil"), "Jo O\u{2019}Neil");
    }
}
