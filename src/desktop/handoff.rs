//! One process owns a profile. A second launch hands its link to that one and
//! ends. The address is checked again on arrival and never touches the disk.
use super::{address, profile_recovery::PreflightLoss, Result};
use floe::profile::Profile;
use std::{
    io::{self, Read, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};
use url::Url;

/// Longer than any address floe opens, and short enough to read at once.
const LIMIT: usize = 64 * 1024;
const PATIENCE: Duration = Duration::from_secs(2);

/// Open the profile in `root`, or give `link` to the floe that has it open.
/// Nothing is left to do for this process in the second case.
pub fn claim(root: &Path, link: Option<&Url>) -> io::Result<Option<(Profile, PreflightLoss)>> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match super::profile_recovery::unlock(root) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if send(root, link).is_ok() {
                    return Ok(None);
                }
                // It is still starting, or about to end. Then the profile is
                // free in a moment and this process opens the link itself.
                if Instant::now() >= until {
                    return Err(e);
                }
                thread::sleep(Duration::from_millis(100));
            }
            opened => return opened.map(Some),
        }
    }
}

/// Hear from later launches. `open` gets an address, or nothing when floe was
/// only started again, and tells whether this process will show it.
pub fn listen(root: &Path, open: impl Fn(Option<Url>) -> bool + Send + 'static) -> Result<()> {
    native::listen(root, move |stream| {
        let taken = receive(stream).is_some_and(&open);
        let _ = stream.write_all(&[u8::from(taken)]);
    })
}

/// Give `url` to the floe that owns the profile in `root`.
fn send(root: &Path, url: Option<&Url>) -> Result<()> {
    let text = url.map_or("", Url::as_str).as_bytes();
    if text.len() > LIMIT {
        return Err("Address too long".into());
    }
    let mut stream = native::connect(root)?;
    let mut message = (text.len() as u32).to_le_bytes().to_vec();
    message.extend_from_slice(text);
    stream.write_all(&message)?;
    let mut taken = [0];
    stream.read_exact(&mut taken)?;
    if taken != [1] {
        return Err("Not accepted".into());
    }
    Ok(())
}

fn receive(stream: &mut impl Read) -> Option<Option<Url>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).ok()?;
    let length = u32::from_le_bytes(length) as usize;
    if length > LIMIT {
        return None;
    }
    let mut text = vec![0; length];
    stream.read_exact(&mut text).ok()?;
    if text.is_empty() {
        return Some(None);
    }
    let url = Url::parse(std::str::from_utf8(&text).ok()?).ok()?;
    address::viewable(&url).then_some(Some(url))
}

/// A socket in the profile folder that only its owner can use.
#[cfg(unix)]
mod native {
    use super::*;
    use std::{
        fs,
        os::{
            fd::AsRawFd,
            unix::{
                fs::{FileTypeExt, PermissionsExt},
                net::{UnixListener, UnixStream},
            },
        },
    };

    const NAME: &str = "handoff.sock";

    fn trusted(stream: &UnixStream) -> io::Result<()> {
        let (mut user, mut group) = (0, 0);
        // The descriptor is open, and both numbers outlive the call.
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut user, &mut group) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if user != unsafe { libc::geteuid() } {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))
    }

    pub fn listen(root: &Path, answer: impl Fn(&mut UnixStream) + Send + 'static) -> Result<()> {
        let path = root.join(NAME);
        // The profile is locked, so a socket that is already there is dead.
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        thread::Builder::new()
            .name("handoff".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    match stream {
                        Ok(mut stream) if trusted(&stream).is_ok() => answer(&mut stream),
                        Ok(_) => (),
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                }
            })?;
        Ok(())
    }

    pub fn connect(root: &Path) -> Result<UnixStream> {
        let stream = UnixStream::connect(root.join(NAME))?;
        trusted(&stream)?;
        Ok(stream)
    }
}

/// A named pipe for the same user on this computer. Its name is new with every
/// start and stands in the private profile folder, so no one can wait under it.
#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        fs,
        os::windows::{
            fs::OpenOptionsExt,
            io::{AsRawHandle, FromRawHandle},
        },
    };
    use windows::{
        core::{w, HSTRING},
        Win32::{
            Foundation::{LocalFree, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL},
            Security::{
                Authorization::{
                    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                },
                PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
            },
            Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
            System::Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe,
                GetNamedPipeServerProcessId, PeekNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
            },
            UI::WindowsAndMessaging::AllowSetForegroundWindow,
        },
    };

    const NAME: &str = "handoff.id";

    /// Blocking pipe reads know no timeout, so look before each one.
    pub struct Pipe {
        file: fs::File,
        until: Instant,
    }

    impl Pipe {
        fn handle(&self) -> HANDLE {
            HANDLE(self.file.as_raw_handle())
        }

        /// Whether bytes are waiting. Fails once the other end is gone.
        fn ready(&self) -> io::Result<bool> {
            let mut waiting = 0;
            // The handle is open and the count outlives the call.
            unsafe { PeekNamedPipe(self.handle(), None, 0, None, Some(&mut waiting), None) }?;
            Ok(waiting > 0)
        }
    }

    impl Read for Pipe {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            while !self.ready()? {
                if Instant::now() >= self.until {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                thread::sleep(Duration::from_millis(5));
            }
            self.file.read(bytes)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.file.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn full_name(id: &str) -> String {
        format!(r"\\.\pipe\floe-{id}")
    }

    fn create(id: &str) -> Result<fs::File> {
        // Only the owner of this pipe, which is the user who runs floe. A web
        // page's process has a lower integrity level and is refused as well.
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // Every pointer lives through its call, and the pipe copies the rules.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:P(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
            let rules = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let pipe = CreateNamedPipeW(
                &HSTRING::from(full_name(id)),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                LIMIT as u32 + 4,
                0,
                Some(&rules),
            );
            let error = io::Error::last_os_error();
            LocalFree(Some(HLOCAL(descriptor.0)));
            if pipe.is_invalid() {
                return Err(error.into());
            }
            Ok(fs::File::from_raw_handle(pipe.0))
        }
    }

    pub fn listen(root: &Path, answer: impl Fn(&mut Pipe) + Send + 'static) -> Result<()> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut pipe = Pipe {
            file: create(&id)?,
            until: Instant::now(),
        };
        let mut note = tempfile::Builder::new()
            .prefix(".floe-")
            .tempfile_in(root)?;
        note.write_all(id.as_bytes())?;
        note.persist(root.join(NAME))?;
        thread::Builder::new()
            .name("handoff".into())
            .spawn(move || loop {
                // The handle belongs to `pipe`, which lives as long as this.
                match unsafe { ConnectNamedPipe(pipe.handle(), None) } {
                    Err(e) if e.code() != ERROR_PIPE_CONNECTED.to_hresult() => {
                        thread::sleep(Duration::from_millis(100));
                    }
                    _ => {
                        pipe.until = Instant::now() + PATIENCE;
                        answer(&mut pipe);
                        // Closing at once would take the answer with it.
                        while pipe.ready().is_ok() && Instant::now() < pipe.until {
                            thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
                let _ = unsafe { DisconnectNamedPipe(pipe.handle()) };
            })?;
        Ok(())
    }

    pub fn connect(root: &Path) -> Result<Pipe> {
        let id = fs::read_to_string(root.join(NAME))?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Unexpected pipe name".into());
        }
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .write(true)
            // SECURITY_IDENTIFICATION: the other end may not act as this one.
            .security_qos_flags(0x0001_0000);
        let until = Instant::now() + PATIENCE;
        let file = loop {
            match options.open(full_name(&id)) {
                // Another launch is being heard. That takes a few milliseconds.
                Err(e)
                    if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                        && Instant::now() < until =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                opened => break opened?,
            }
        };
        let pipe = Pipe { file, until };
        // Windows lets only the program that was just started come forward,
        // unless that one passes it on.
        let mut owner = 0;
        unsafe {
            if GetNamedPipeServerProcessId(pipe.handle(), &mut owner).is_ok() {
                let _ = AllowSetForegroundWindow(owner);
            }
        }
        Ok(pipe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    const SOON: Duration = Duration::from_secs(5);

    fn listener(root: &Path) -> mpsc::Receiver<Option<Url>> {
        let (tx, rx) = mpsc::channel();
        listen(root, move |url| tx.send(url).is_ok()).unwrap();
        rx
    }

    #[test]
    fn a_second_launch_gives_its_link_to_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let heard = listener(dir.path());
        for link in [
            "https://example.org/a?b=%C3%A9#c",
            "http://127.0.0.1:8080/callback?code=once",
        ] {
            let link = Url::parse(link).unwrap();
            send(dir.path(), Some(&link)).unwrap();
            assert_eq!(heard.recv_timeout(SOON).unwrap(), Some(link));
        }
        // Started without a link: the window only has to come forward.
        send(dir.path(), None).unwrap();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), None);
        // An address from a page or a mail can hold a callback parameter.
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let path = file.unwrap().path();
            if path.is_file() {
                let bytes = std::fs::read(&path).unwrap_or_default();
                assert!(!String::from_utf8_lossy(&bytes).contains("once"));
            }
        }
    }

    #[test]
    fn a_launch_beside_a_running_floe_hands_over_and_ends() {
        let dir = tempfile::tempdir().unwrap();
        // What a running floe holds. The credential store is never asked.
        let lock = std::fs::File::create_new(dir.path().join("profile.lock")).unwrap();
        lock.try_lock().unwrap();
        // It hears late, because it is still starting.
        let (root, (tx, rx)) = (dir.path().to_path_buf(), mpsc::channel());
        let first = thread::spawn(move || {
            thread::sleep(Duration::from_millis(250));
            listen(&root, move |url| tx.send(url).is_ok()).unwrap();
        });
        let link = Url::parse("https://example.org/").unwrap();
        assert!(claim(dir.path(), Some(&link)).unwrap().is_none());
        assert_eq!(rx.recv_timeout(SOON).unwrap(), Some(link));
        first.join().unwrap();
    }

    #[test]
    fn a_floe_that_is_closing_does_not_swallow_the_link() {
        let dir = tempfile::tempdir().unwrap();
        listen(dir.path(), |_| false).unwrap();
        assert!(send(dir.path(), None).is_err());
    }

    #[test]
    fn only_addresses_a_tab_could_open_get_through() {
        let dir = tempfile::tempdir().unwrap();
        let heard = listener(dir.path());
        for link in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert!(send(dir.path(), Some(&Url::parse(link).unwrap())).is_err());
        }
        let long = format!("https://example.org/{}", "a".repeat(LIMIT));
        assert!(send(dir.path(), Some(&Url::parse(&long).unwrap())).is_err());
        assert!(heard.try_recv().is_err());
        // The listener is still there for the next one.
        send(dir.path(), None).unwrap();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), None);
    }

    #[test]
    fn profiles_do_not_hear_each_other() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert!(send(one.path(), None).is_err(), "nobody is there");
        let (first, second) = (listener(one.path()), listener(two.path()));
        send(two.path(), None).unwrap();
        assert_eq!(second.recv_timeout(SOON).unwrap(), None);
        assert!(first.try_recv().is_err());
    }

    #[test]
    fn what_an_earlier_run_left_behind_is_no_obstacle() {
        let dir = tempfile::tempdir().unwrap();
        drop(listener(dir.path()));
        let heard = listener(dir.path());
        send(dir.path(), None).unwrap();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_reach_the_socket() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let _heard = listener(dir.path());
        let mode = std::fs::metadata(dir.path().join("handoff.sock"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
