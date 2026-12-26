#![cfg(target_os = "linux")]
use super::*;

/// A folder in memory and a state folder, for one test. Both go with it.
pub(in crate::schedule) struct Room {
    pub shm: PathBuf,
    pub state: PathBuf,
}

impl Room {
    pub fn new(name: &str) -> Self {
        let name = format!("borg-test-{name}-{}", std::process::id());
        let room = Self { shm: Path::new("/dev/shm").join(&name), state: std::env::temp_dir().join(name) };
        for dir in [&room.shm, &room.state] {
            let _ = fs::remove_dir_all(dir);
            create(dir).unwrap();
        }
        room
    }

    pub fn memory(&self) -> Memory {
        Memory::at(&self.shm)
    }

    pub fn user(&self) -> PathBuf {
        self.shm.join(format!("borg-{}", user()))
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        for dir in [&self.shm, &self.state] {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn pointer(folder: &Folder) -> Pointer {
    Pointer::new("boot", 7, folder)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().mode() & 0o777
}

#[test]
fn a_folder_is_private_tells_nothing_and_is_found_again() {
    let room = Room::new("private");
    let memory = room.memory();
    // Somebody may have made it wider before.
    fs::create_dir(room.user()).unwrap();
    fs::set_permissions(room.user(), fs::Permissions::from_mode(0o755)).unwrap();
    let folder = memory.make(&room.state).unwrap();
    let own = room.user().join(&folder.place.folder);
    assert_eq!((mode(&room.user()), mode(&own)), (0o700, 0o700));
    let name = &folder.place.folder;
    assert!(name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
    fs::write(folder.file("queue.json"), "x").unwrap();
    assert_eq!(fs::read(own.join("queue.json")).unwrap(), b"x");
    let Reach::There(again) = memory.reach(&pointer(&folder), &room.state) else { panic!("not found again") };
    assert_eq!(again.generation, folder.generation);
    let made = memory.make(&room.state).unwrap();
    assert!(!made.file("queue.json").exists(), "what an earlier move left is no queue");
    assert_ne!(folder_of(&room.state).unwrap(), folder_of(&room.shm).unwrap());
    // A view finds it open to others, and leaves the rest to the next writer.
    for dir in [&room.user(), &own] {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
        let Reach::There(open) = memory.reach(&pointer(&folder), &room.state) else { panic!("not found again") };
        assert_eq!(mode(dir), 0o755, "a view changes nothing");
        open.close().unwrap();
        assert_eq!((mode(&room.user()), mode(&own)), (0o700, 0o700));
    }
}

#[test]
fn a_place_is_gone_only_for_somebody_who_would_see_it() {
    let room = Room::new("reach");
    let memory = room.memory();
    let folder = memory.make(&room.state).unwrap();
    let pointer = pointer(&folder);
    let hidden = |memory: &Memory, pointer: &Pointer, state: &Path| match memory.reach(pointer, state) {
        Reach::Hidden(why) => why.to_string(),
        other => panic!("{other:?}"),
    };
    // Another /dev/shm: another folder, or another file system with the same number.
    let elsewhere = Room::new("reach-other");
    assert!(hidden(&elsewhere.memory(), &pointer, &room.state).contains("another one here"));
    let mut mounted = Pointer::new("boot", 7, &folder);
    mounted.memory.device += 1;
    assert!(hidden(&memory, &mounted, &room.state).contains("another one here"));
    let none = Memory::at(&room.shm.join("none"));
    assert!(hidden(&none, &pointer, &room.state).contains("No such file"));
    assert!(matches!(memory.reach(&pointer, &elsewhere.state), Reach::Another(Some(_))), "a copied state folder has the same pointer");
    fs::remove_dir_all(room.user().join(&folder.place.folder)).unwrap();
    assert!(matches!(memory.reach(&pointer, &room.state), Reach::Gone));
    assert!(matches!(memory.reach(&pointer, &elsewhere.state), Reach::Another(None)));
    fs::remove_dir_all(room.user()).unwrap();
    assert!(matches!(memory.reach(&pointer, &room.state), Reach::Gone));
    // Somebody else took the name after it was gone.
    std::os::unix::fs::symlink(&elsewhere.shm, room.user()).unwrap();
    assert!(matches!(memory.reach(&pointer, &room.state), Reach::Gone));
}

#[test]
fn a_state_folder_is_its_owners_alone() {
    let room = Room::new("whose");
    let meta = fs::metadata(&room.state).unwrap();
    owned(&room.state, &meta, user()).unwrap();
    let error = owned(&room.state, &meta, user() + 1).unwrap_err();
    assert!(error.to_string().contains(&format!("belongs to user number {}, and this borg runs as {}", user(), user() + 1)), "{error}");
    assert!(unreachable(&error.into()), "a view says that it cannot be used, not that it is damaged");
}

#[test]
fn a_place_is_made_again_where_it_was_whatever_number_its_user_has_here() {
    let room = Room::new("mapped");
    let own = room.memory();
    // In a user namespace it may be another one. The pointer's number is the one for everybody.
    let mut mapped = pointer(&own.make(&room.state).unwrap());
    fs::remove_dir_all(room.user()).unwrap();
    mapped.memory.user += 1;
    assert!(matches!(own.reach(&mapped, &room.state), Reach::Gone));
    own.remake(mapped.place()).unwrap();
    assert!(matches!(own.reach(&mapped, &room.state), Reach::There(_)));
    assert!(!room.user().exists());
}

#[test]
fn nothing_of_somebody_else_no_link_and_no_shared_folder_is_used() {
    let room = Room::new("foreign");
    let own = room.memory();
    let stranger = Memory { user: own.user + 1, ..own.clone() };
    let place = own.make(&room.state).unwrap().place;
    let error = stranger.remake(&place).unwrap_err();
    assert!(matches!(error, PlaceError::Foreign(_)) && error.matters(), "{error}");
    let mapped = Memory { shared: || false, ..own.clone() };
    assert!(own.gone(&error) && !mapped.gone(&error), "in a user namespace it may be this user's own");
    fs::remove_dir_all(room.user()).unwrap();
    let elsewhere = Room::new("foreign-other");
    std::os::unix::fs::symlink(&elsewhere.shm, room.user()).unwrap();
    assert!(matches!(own.make(&room.state).unwrap_err(), PlaceError::NoFolder(_)));
    assert_eq!(fs::read_dir(&elsewhere.shm).unwrap().count(), 0, "nothing was made behind the link");
    fs::remove_file(room.user()).unwrap();
    fs::write(room.user(), "").unwrap();
    assert!(matches!(own.make(&room.state).unwrap_err(), PlaceError::NoFolder(_)));
    fs::remove_file(room.user()).unwrap();
    // Everybody may write and nothing keeps what is there.
    fs::set_permissions(&room.shm, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(matches!(own.make(&room.state).unwrap_err(), PlaceError::Unsafe));
    fs::set_permissions(&room.shm, fs::Permissions::from_mode(0o1777)).unwrap();
    own.make(&room.state).unwrap();
    let sandbox = Memory { shared: || false, ..own };
    let error = sandbox.make(&room.state).unwrap_err();
    assert!(matches!(error, PlaceError::Private) && !error.matters());
}

#[test]
fn a_folder_on_a_disk_is_no_memory() {
    let on_disk = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(matches!(Memory::at(on_disk).make(on_disk).unwrap_err(), PlaceError::Unsafe));
}

/// Jobs that end at the same moment both make it.
#[test]
fn a_folder_beside_the_queues_is_never_emptied() {
    let room = Room::new("beside");
    let memory = room.memory();
    let queue = memory.make(&room.state).unwrap();
    assert!(memory.beside(&room.state, false).is_err());
    let beside = memory.beside(&room.state, true).unwrap();
    let file = beside.file("record");
    fs::write(&file, "x").unwrap();
    assert!(beside.place.folder.strip_suffix(BESIDE) == Some(&queue.place.folder) && !queue.file("record").exists());
    let again = memory.fill(&memory.open().unwrap(), &beside.place, false).unwrap();
    assert_eq!(fs::read(again.file("record")).unwrap(), b"x");
    memory.make(&room.state).unwrap();
    assert!(file.exists());
    fs::remove_dir_all(room.user().join(&beside.place.folder)).unwrap();
    let view = Memory { shared: || false, ..room.memory() };
    assert!(matches!(view.beside(&room.state, true), Err(PlaceError::Private)), "nobody else would see it");
}
