// SPDX-License-Identifier: MPL-2.0

//! The core's file dialogs as Android's own pickers. The core works with paths and Android with documents, so the
//! shell stands between them: what a person picks is copied into the app's cache before the core hears of it, and what
//! the core writes goes there first and then to where the person said.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_app_driver::native::{Ask, Dialogs, Pick};

use crate::Shell;

/// The pickers of the process: each question by its number, until its answer comes.
pub struct Pickers {
    shell: Arc<dyn Shell>,
    asked: Mutex<Asked>,
}

#[derive(Default)]
struct Asked {
    last: i32,
    waiting: BTreeMap<i32, Sender<Vec<PathBuf>>>,
}

/// What a question asks for, in the shell's word, and the name it proposes.
fn words(pick: &Pick) -> (&'static str, &str) {
    match pick {
        Pick::File => ("file", ""),
        Pick::Files => ("files", ""),
        Pick::Folder => ("folder", ""),
        Pick::Into => ("into", ""),
        Pick::Save(name) => ("save", name),
    }
}

impl Pickers {
    /// None open.
    #[must_use]
    pub fn new(shell: Arc<dyn Shell>) -> Pickers {
        Pickers {
            shell,
            asked: Mutex::default(),
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answer to the question `id`: the files' paths, a line each; empty where the person picked nothing.
    pub fn answered(&self, id: i32, paths: &str) {
        let waits = self.held().waiting.remove(&id);
        if let Some(to) = waits {
            let _ = to.send(paths.lines().map(PathBuf::from).collect());
        }
    }
}

impl Dialogs for Pickers {
    fn ask(&self, ask: &Ask) -> Vec<PathBuf> {
        let (to, answer) = channel();
        let id = {
            let mut a = self.held();
            a.last = a.last.wrapping_add(1);
            let id = a.last;
            a.waiting.insert(id, to);
            id
        };
        let (what, name) = words(&ask.pick);
        self.shell.ask(id, what, name);
        // the shell answers every question, one whose window is gone too
        answer.recv().unwrap_or_default()
    }

    fn written(&self, path: &Path) -> Result<String, String> {
        self.shell.written(path)
    }

    /// No folder of the app's can be looked at here.
    fn open_folder(&self, _: &Path) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    /// A shell that answers each question at once.
    #[derive(Default)]
    struct Script {
        pickers: OnceLock<std::sync::Weak<Pickers>>,
        seen: Mutex<Vec<(i32, String, String)>>,
        answer: &'static str,
    }

    impl Shell for Script {
        fn event(&self, _: i32, _: &str) {}
        fn bytes(&self, _: i32, _: &[u8]) {}
        fn picture(&self, _: i32) {}
        fn ask(&self, id: i32, what: &str, name: &str) {
            self.seen.lock().unwrap().push((id, what.to_owned(), name.to_owned()));
            let pickers = self.pickers.get().and_then(std::sync::Weak::upgrade).unwrap();
            // an answer to another question, a late one of an earlier page's, is nobody's
            pickers.answered(id + 7, "/late");
            pickers.answered(id, self.answer);
        }
        fn written(&self, path: &Path) -> Result<String, String> {
            Ok(format!("Download/{}", path.file_name().unwrap().to_string_lossy()))
        }
        fn update(&self, _: &str) {}
        fn browse(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn over(answer: &'static str) -> (Arc<Script>, Arc<Pickers>) {
        let script = Arc::new(Script {
            answer,
            ..Script::default()
        });
        let pickers = Arc::new(Pickers::new(Arc::clone(&script) as Arc<dyn Shell>));
        script.pickers.set(Arc::downgrade(&pickers)).unwrap();
        (script, pickers)
    }

    #[test]
    fn a_question_goes_to_the_shell_and_its_own_answer_comes_back() {
        let (script, pickers) = over("/in/1/a b.nor\n/in/1/a b.nand");
        let picked = pickers.ask(&Ask::of(ngfxe_app_proto::protocol::PickFor::Images, None));
        assert_eq!(
            picked,
            [PathBuf::from("/in/1/a b.nor"), PathBuf::from("/in/1/a b.nand")]
        );
        assert_eq!(pickers.ask(&Ask::export("p.zip")).len(), 2);
        let seen = script.seen.lock().unwrap();
        assert_eq!(seen[0].1, "files");
        assert_eq!((seen[1].1.as_str(), seen[1].2.as_str()), ("save", "p.zip"));
        assert_ne!(seen[0].0, seen[1].0);
        assert_eq!(
            pickers.written(Path::new("/out/2/p.zip")),
            Ok("Download/p.zip".to_owned())
        );
    }

    #[test]
    fn a_question_given_up_is_no_file() {
        let (_script, pickers) = over("");
        assert!(pickers.ask(&Ask::export_everything()).is_empty());
        assert!(pickers.held().waiting.is_empty());
    }
}
