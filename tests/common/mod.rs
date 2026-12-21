//! Shared fixtures for the networking tests: a throw-away PKI generated with the
//! `openssl` command line tool, and local fake servers (plain TCP in-process, TLS
//! through `openssl s_server` driven over pipes by an in-process handler).
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// A bidirectional byte stream a fake server script talks to.
pub trait Duplex: Read + Write {}
impl<T: Read + Write> Duplex for T {}

fn openssl(dir: &Path, args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    Command::new("openssl")
        .current_dir(dir)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// A test certificate authority and leaf certificates it signed.
pub struct Pki {
    dir: PathBuf,
    /// PEM of the CA certificate.
    pub ca_pem: Vec<u8>,
}

/// A leaf certificate and key on disk.
pub struct Leaf {
    pub cert: PathBuf,
    pub key: PathBuf,
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Pki {
    /// Outside CI, only a missing executable may skip the local TLS tests.
    pub fn generate() -> Option<Self> {
        let dir = std::env::temp_dir().join(format!(
            "rusty-gui-pki-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&dir).expect("create private test CA directory");
        // Own the directory before launching the tool so Drop also runs on
        // an unavailable executable, a failing command or an unreadable CA.
        let mut pki = Self {
            dir,
            ca_pem: Vec::new(),
        };
        let result = openssl(
            &pki.dir,
            &[
                "req",
                "-x509",
                "-newkey",
                "ec",
                "-pkeyopt",
                "ec_paramgen_curve:prime256v1",
                "-nodes",
                "-keyout",
                "ca.key",
                "-out",
                "ca.pem",
                "-subj",
                "/CN=Rusty Test CA",
                "-days",
                "2",
                "-addext",
                "basicConstraints=critical,CA:TRUE",
                "-addext",
                "keyUsage=critical,keyCertSign,cRLSign",
            ],
        );
        match result {
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound && std::env::var_os("CI").is_none() =>
            {
                eprintln!("SKIPPED: the `openssl` command line tool is not available");
                return None;
            }
            Err(e) => panic!("could not start openssl for the test CA: {e}"),
            Ok(status) => assert!(status.success(), "test CA generation failed: {status}"),
        }
        pki.ca_pem = fs::read(pki.dir.join("ca.pem")).expect("read generated test CA");
        Some(pki)
    }

    /// Issues a server leaf for the given subject alternative names
    /// (for example `DNS:localhost,IP:127.0.0.1`) valid for `days` days.
    pub fn leaf(&self, name: &str, san: &str, days: u32) -> Leaf {
        self.issue(name, san, &["-days", &days.to_string()])
    }

    /// A leaf whose validity ended in 2020, or `None` when this `openssl` cannot
    /// set explicit validity dates.
    pub fn expired_leaf(&self) -> Option<Leaf> {
        self.try_issue(
            "expired",
            "DNS:localhost,IP:127.0.0.1",
            &[
                "-not_before",
                "20200101000000Z",
                "-not_after",
                "20200102000000Z",
            ],
        )
    }

    fn issue(&self, name: &str, san: &str, validity: &[&str]) -> Leaf {
        self.try_issue(name, san, validity).expect("issue leaf")
    }

    fn try_issue(&self, name: &str, san: &str, validity: &[&str]) -> Option<Leaf> {
        let key = format!("{name}.key");
        let csr = format!("{name}.csr");
        let cert = format!("{name}.pem");
        let ext = format!("{name}.cnf");
        fs::write(
            self.dir.join(&ext),
            format!(
                "subjectAltName={san}\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature\nextendedKeyUsage=serverAuth\n"
            ),
        )
        .expect("write ext");
        assert!(
            openssl(
                &self.dir,
                &[
                    "req",
                    "-new",
                    "-newkey",
                    "ec",
                    "-pkeyopt",
                    "ec_paramgen_curve:prime256v1",
                    "-nodes",
                    "-keyout",
                    &key,
                    "-out",
                    &csr,
                    "-subj",
                    "/CN=Rusty Test Leaf",
                ],
            )
            .expect("run openssl req for the test leaf")
            .success()
        );
        let mut args = vec![
            "x509",
            "-req",
            "-in",
            &csr,
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-CAcreateserial",
            "-out",
            &cert,
            "-extfile",
            &ext,
        ];
        args.extend_from_slice(validity);
        if !openssl(&self.dir, &args)
            .expect("run openssl x509 for the test leaf")
            .success()
        {
            return None;
        }
        Some(Leaf {
            cert: self.dir.join(cert),
            key: self.dir.join(key),
        })
    }

    /// A leaf valid for localhost and 127.0.0.1.
    pub fn localhost(&self) -> Leaf {
        self.leaf("localhost", "DNS:localhost,IP:127.0.0.1", 2)
    }
}

impl Drop for Pki {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Pipes to an `openssl s_server` child: `read` yields decrypted client bytes and
/// `write` sends bytes to the client.
pub struct ServerPipe {
    out: std::process::ChildStdout,
    input: Option<std::process::ChildStdin>,
}

impl Read for ServerPipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.out.read(buf)
    }
}

impl Write for ServerPipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match &mut self.input {
            Some(w) => w.write(buf),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.input {
            Some(w) => w.flush(),
            None => Ok(()),
        }
    }
}

impl ServerPipe {
    /// Closes the write side so the server sends `close_notify`.
    pub fn close(&mut self) {
        self.input = None;
    }
}

/// Checks that a higher-level client reached certificate validation. A closed
/// socket or an unrelated protocol error must not satisfy a trust test.
pub fn assert_certificate_rejected<T>(result: Result<T, rusty_gui::ipc::IpcError>) {
    use rusty_gui::{ipc::IpcError, net::tls::TlsError};
    let Err(err) = result else {
        panic!("unexpectedly accepted the server certificate");
    };
    let IpcError::Io(io) = &err else {
        panic!("expected a TLS error, got {err:?}");
    };
    assert!(
        matches!(
            io.get_ref().and_then(|e| e.downcast_ref::<TlsError>()),
            Some(TlsError::Certificate(_))
        ),
        "expected certificate rejection, got {err:?}"
    );
}

/// A one-connection TLS server. Dropping it also reaps the child on failure.
pub struct TlsFake {
    pub port: u16,
    child: Child,
    thread: Option<JoinHandle<()>>,
}

/// Ports handed out so far in this process. The kernel may hand the same ephemeral
/// port to two concurrent tests once the probe listener is dropped.
static USED_PORTS: Mutex<Vec<u16>> = Mutex::new(Vec::new());

fn free_port(used: &mut Vec<u16>) -> u16 {
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .unwrap_or(0);
        if port != 0 && !used.contains(&port) {
            used.push(port);
            return port;
        }
    }
}

impl TlsFake {
    /// Serve a certificate without entering the interactive stdin loop.
    /// On Windows a redirected stdin can be processed before the TLS handshake.
    pub fn handshake_only(leaf: &Leaf, extra: &[&str]) -> Self {
        Self::launch(leaf, extra, true)
    }

    /// Run a script on the server's decrypted application stream.
    pub fn start(
        leaf: &Leaf,
        extra: &[&str],
        script: impl FnOnce(&mut ServerPipe) + Send + 'static,
    ) -> Self {
        let mut server = Self::launch(leaf, extra, false);
        let input = server.child.stdin.take();
        let out = server.child.stdout.take().expect("stdout");
        server.thread = Some(thread::spawn(move || {
            let mut pipe = ServerPipe { out, input };
            script(&mut pipe);
        }));
        server
    }

    fn launch(leaf: &Leaf, extra: &[&str], handshake_only: bool) -> Self {
        // Serialize start-up so one test's probe cannot connect to another's server.
        let mut used = USED_PORTS.lock().unwrap_or_else(|p| p.into_inner());
        let port = free_port(&mut used);
        let mut command = Command::new("openssl");
        command.arg("s_server");
        if handshake_only {
            command
                .arg("-www")
                .stdin(Stdio::null())
                .stdout(Stdio::null());
        } else {
            command.stdin(Stdio::piped()).stdout(Stdio::piped());
        }
        let child = command
            .args([
                "-quiet",
                "-naccept",
                "2",
                "-accept",
                &format!("127.0.0.1:{port}"),
            ])
            .arg("-cert")
            .arg(&leaf.cert)
            .arg("-key")
            .arg(&leaf.key)
            .args(["-alpn", "http/1.1"])
            .args(extra)
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn openssl s_server");
        let mut server = Self {
            port,
            child,
            thread: None,
        };
        // Wait until the port accepts connections. The probe connection is
        // rejected by the TLS layer and the server goes back to listening.
        let deadline = Instant::now() + Duration::from_secs(5);
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if let Some(status) = server.child.try_wait().expect("check s_server") {
                panic!("s_server exited before listening: {status}");
            }
            assert!(Instant::now() < deadline, "s_server did not start");
            thread::sleep(Duration::from_millis(20));
        }
        server
    }

    /// Waits for the script to finish and reaps the server.
    pub fn finish(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for TlsFake {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An in-process plaintext TCP server running `script` once per connection.
pub struct PlainFake {
    pub port: u16,
    thread: Option<JoinHandle<()>>,
}

impl PlainFake {
    /// Accepts exactly `connections` clients, passing the zero-based index to `script`.
    pub fn start(
        connections: usize,
        script: impl Fn(usize, &mut TcpStream) + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let thread = thread::spawn(move || {
            for i in 0..connections {
                let Ok((mut s, _)) = listener.accept() else {
                    return;
                };
                let _ = s.set_read_timeout(Some(IO_TIMEOUT));
                let _ = s.set_write_timeout(Some(IO_TIMEOUT));
                script(i, &mut s);
            }
        });
        Self {
            port,
            thread: Some(thread),
        }
    }

    /// Waits for the server thread (it exits after its last connection).
    pub fn finish(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Reads one HTTP request head (up to the blank line) and returns it as text.
pub fn read_head<R: Read + ?Sized>(conn: &mut R) -> String {
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match conn.read(&mut b) {
            Ok(1) => head.push(b[0]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// The value of a header in a request head, case-insensitively.
pub fn head_header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

use std::sync::Arc;

use rusty_gui::scene::{
    CirclePrim, ImageData, ImagePrim, LinePrim, Quad, Scene, SceneBuilder, Shadow, TextRun,
};
use rusty_gui::{Color, CornerRadii, FontWeight, LayerId, Point, Rect};

/// In-file xorshift64* generator (no external crates).
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() >> 33) as u32 % n.max(1)
    }
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }
    pub fn color(&mut self, translucent: bool) -> Color {
        let a = if translucent && self.chance(50) {
            self.below(200) as u8 + 40
        } else {
            255
        };
        Color::rgba(
            self.below(256) as u8,
            self.below(256) as u8,
            self.below(256) as u8,
            a,
        )
    }
}

pub const SCENE_W: f32 = 320.0;
pub const SCENE_H: f32 = 240.0;

fn rand_rect(rng: &mut Rng, max_w: f32, max_h: f32) -> Rect {
    let w = rng.range(4.0, max_w);
    let h = rng.range(4.0, max_h);
    Rect::new(
        rng.range(-10.0, SCENE_W - w * 0.5),
        rng.range(-10.0, SCENE_H - h * 0.5),
        w,
        h,
    )
}

/// Records one random primitive (optionally wrapped in a clip/transform) into `b`.
pub fn random_primitive(b: &mut SceneBuilder, rng: &mut Rng, images: &[Arc<ImageData>]) {
    let kind = rng.below(10);
    let clip = rng.chance(25).then(|| rand_rect(rng, 160.0, 120.0));
    let shift = rng
        .chance(25)
        .then(|| Point::new(rng.range(-8.0, 8.0), rng.range(-8.0, 8.0)));
    let draw = |b: &mut SceneBuilder, rng: &mut Rng| match kind {
        0..=3 => {
            let r = rand_rect(rng, 120.0, 80.0);
            let radius = rng.range(0.0, 10.0);
            if rng.chance(50) {
                b.quad(Quad::filled(r, CornerRadii::all(radius), rng.color(true)));
            } else {
                b.quad(Quad::new(
                    r,
                    CornerRadii::all(radius),
                    rng.color(true),
                    rng.color(false),
                    rng.range(1.0, 3.0),
                ));
            }
        }
        4 => {
            let r = rand_rect(rng, 100.0, 60.0);
            b.shadow(Shadow::custom(
                r,
                CornerRadii::all(rng.range(0.0, 8.0)),
                Point::new(rng.range(-4.0, 4.0), rng.range(0.0, 6.0)),
                rng.range(2.0, 12.0),
                rng.range(0.0, 3.0),
                Color::rgba(0, 0, 0, 90),
            ));
        }
        5 | 6 => {
            const WORDS: [&str; 5] = ["Alpha", "Save changes", "Hello, world", "gW0", "Settings"];
            b.text(TextRun::new(
                WORDS[rng.below(5) as usize],
                Point::new(
                    rng.range(0.0, SCENE_W - 40.0),
                    rng.range(0.0, SCENE_H - 20.0),
                ),
                rng.range(11.0, 22.0),
                if rng.chance(50) {
                    FontWeight::Regular
                } else {
                    FontWeight::SemiBold
                },
                rng.color(false),
            ));
        }
        7 => {
            b.line(LinePrim::new(
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                rng.range(1.0, 4.0),
                rng.color(true),
            ));
        }
        8 => {
            b.circle(CirclePrim::new(
                Point::new(rng.range(0.0, SCENE_W), rng.range(0.0, SCENE_H)),
                rng.range(2.0, 24.0),
                rng.color(true),
            ));
        }
        _ => {
            if let Some(image) = images.get(rng.below(images.len() as u32) as usize) {
                let r = rand_rect(rng, 64.0, 48.0);
                b.image(ImagePrim::new(
                    r,
                    CornerRadii::all(rng.range(0.0, 6.0)),
                    rng.range(0.4, 1.0),
                    image.clone(),
                ));
            }
        }
    };
    let layer = if rng.chance(10) {
        LayerId::POPOVER
    } else {
        LayerId::BASE
    };
    b.with_layer(layer, |b| {
        let mut inner = |b: &mut SceneBuilder| match shift {
            Some(s) => b.with_transform(s, |b| draw(b, rng)),
            None => draw(b, rng),
        };
        match clip {
            Some(c) => b.with_clip(c, |b| inner(b)),
            None => inner(b),
        }
    });
}

pub fn random_images(rng: &mut Rng) -> Vec<Arc<ImageData>> {
    (0..3)
        .map(|_| {
            let (w, h) = (2 + rng.below(6), 2 + rng.below(6));
            let mut bytes = Vec::new();
            for _ in 0..w * h {
                let c = rng.color(true);
                bytes.extend([c.r, c.g, c.b, c.a]);
            }
            Arc::new(ImageData::new(w, h, bytes).unwrap_or_else(|| panic!("valid image")))
        })
        .collect()
}

/// A seeded random scene of `count` primitives.
pub fn random_scene(seed: u64, count: usize) -> Scene {
    let mut rng = Rng::new(seed);
    let images = random_images(&mut rng);
    let mut b = SceneBuilder::with_background(Color::rgb(240, 240, 244));
    for _ in 0..count {
        random_primitive(&mut b, &mut rng, &images);
    }
    b.finish()
}
