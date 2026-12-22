use super::*;
use std::path::PathBuf;

/// A folder that only this test uses, instead of the real one. It is deleted
/// afterwards.
pub(crate) struct TestFolder(PathBuf);

impl TestFolder {
    pub(crate) fn new() -> Self {
        let name = format!("monypolo-test-{}", Uuid::new_v4());
        TestFolder(std::env::temp_dir().join(name))
    }

    pub(crate) fn open(&self) -> SaveFile {
        SaveFile::open(Some(&self.0))
    }

    /// Writes the first file, as if the game had left it behind.
    fn write(&self, content: impl AsRef<[u8]>) {
        fs::create_dir_all(&self.0).unwrap();
        fs::write(self.0.join("player-1.json"), content).unwrap();
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn saved(address: &str, name: &str, token: Option<Uuid>) -> Saved {
    Saved {
        address: address.to_owned(),
        name: name.to_owned(),
        token,
    }
}

#[test]
fn what_is_saved_is_there_the_next_time() {
    let folder = TestFolder::new();
    let mut file = folder.open();
    assert_eq!(*file.saved(), Saved::default());
    let first = saved("192.168.1.20:8080", "Éléonore", Some(Uuid::new_v4()));
    file.update(|saved| *saved = first.clone());
    drop(file);

    let mut file = folder.open();
    assert_eq!(*file.saved(), first);
    // Nothing of a longer text is left over.
    file.update(|saved| saved.token = None);
    file.update(|saved| saved.name = "A".to_owned());
    drop(file);
    let last = saved("192.168.1.20:8080", "A", None);
    assert_eq!(*folder.open().saved(), last);
}

#[test]
fn games_that_run_at_the_same_time_have_their_own_files() {
    let folder = TestFolder::new();
    let names = ["Ann", "Bob", "Cid"];
    let mut files = names.map(|_| folder.open());
    for (file, name) in files.iter_mut().zip(names) {
        assert_eq!(*file.saved(), Saved::default());
        file.update(|saved| saved.name = name.to_owned());
    }
    // Whoever comes back gets what is free, and not what the others use.
    let [ann, bob, _cid] = files;
    drop(bob);
    let bob = folder.open();
    assert_eq!(bob.saved().name, "Bob");
    drop(ann);
    assert_eq!(folder.open().saved().name, "Ann");
}

#[test]
fn there_is_a_limit_to_how_many_games_remember_something() {
    let folder = TestFolder::new();
    let files: Vec<_> = (0..MOST_FILES).map(|_| folder.open()).collect();
    assert!(files.iter().all(|file| file.file.is_some()));
    let mut one_more = folder.open();
    assert!(one_more.file.is_none());
    one_more.update(|saved| saved.name = "Ann".to_owned());
    assert_eq!(one_more.saved().name, "Ann", "until the game ends");
}

#[test]
fn a_broken_file_is_replaced() {
    let token = Uuid::new_v4();
    let half = format!("{{\"address\": \"localhost:8080\", \"token\": \"{token}");
    let broken: [&[u8]; 9] = [
        b"",
        b"\n",
        b"hello",
        b"null",
        b"[]",
        b"{\"name\": 5}",
        b"{\"token\": \"secret\"}",
        b"\xff\xfe\x00",
        half.as_bytes(),
    ];
    for content in broken {
        let folder = TestFolder::new();
        folder.write(content);
        let what = String::from_utf8_lossy(content);
        let mut file = folder.open();
        assert_eq!(*file.saved(), Saved::default(), "{what:?}");
        file.update(|saved| saved.name = "Ann".to_owned());
        drop(file);
        assert_eq!(folder.open().saved().name, "Ann", "{what:?}");
    }
}

#[test]
fn only_what_makes_sense_is_used() {
    let token = Uuid::new_v4();
    let long = "a".repeat(21);
    for (content, expected) in [
        (
            // From a version that remembers more or less.
            "{\"name\": \"Ann\", \"volume\": 3}".to_owned(),
            saved("", "Ann", None),
        ),
        (
            format!("{{\"name\": \"{long}\", \"address\": \"localhost\", \"token\": \"{token}\"}}"),
            saved("localhost:8080", "", None),
        ),
        (
            format!("{{\"name\": \"Ann\", \"address\": \"a b\", \"token\": \"{token}\"}}"),
            saved("", "Ann", None),
        ),
    ] {
        let folder = TestFolder::new();
        folder.write(&content);
        assert_eq!(*folder.open().saved(), expected, "{content}");
    }
}

#[test]
fn the_game_starts_without_a_place_for_the_file() {
    let folder = TestFolder::new();
    folder.write("a file");
    let file = folder.0.join("player-1.json");
    for impossible in [None, Some(file.as_path())] {
        let mut file = SaveFile::open(impossible);
        assert_eq!(*file.saved(), Saved::default());
        file.update(|saved| saved.name = "Ann".to_owned());
        assert_eq!(file.saved().name, "Ann");
    }
}

#[test]
fn a_file_that_cannot_be_written_is_left_alone() {
    let folder = TestFolder::new();
    // A folder in its place can't be written to on any system.
    fs::create_dir_all(folder.0.join("player-1.json")).unwrap();
    let mut file = folder.open();
    file.update(|saved| saved.name = "Ann".to_owned());
    drop(file);
    assert_eq!(folder.open().saved().name, "Ann", "it is in the next one");
}
