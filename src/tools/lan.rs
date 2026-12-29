//! 手动开启、单次配对的局域网传输。关闭工具或退出时不保留地址、文件列表和会话材料。

use super::*;
use crate::files::ordinary;
#[cfg(target_os = "macos")]
use crate::macos::{check_attachment, interfaces};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::time::SystemTime;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, FILE_SHARE_READ};
type Local = (Ipv4Addr, Ipv4Addr);
type Manifest = Vec<(String, u64)>;
const BLOCK: usize = 48 * 1024;
const WAIT: Duration = Duration::from_secs(120);
pub(super) const TIMER: usize = 105;

fn problem(msg: &str) -> io::Error {
    io::Error::other(msg.to_owned())
}
fn on_lan((ip, mask): Local, peer: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    let host = u32::from(peer) & !mask;
    ip.is_private()
        && peer.is_private()
        && ip != peer
        && (8..=30).contains(&mask.leading_ones())
        && mask.count_ones() == mask.leading_ones()
        && u32::from(ip) & mask == u32::from(peer) & mask
        && host != 0
        && host != !mask
}

/// 只列出本机已有的私有 IPv4 地址。打开工具页面不访问网络，也不扫描其他设备。
#[cfg(windows)]
fn interfaces() -> io::Result<Vec<Local>> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    let mut size = 0;
    unsafe {
        GetIpAddrTable(null_mut(), &mut size, 1);
        if !(4..=1_048_576).contains(&size) {
            return Err(problem("没有可用的局域网地址"));
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        let status = GetIpAddrTable(data.as_mut_ptr().cast(), &mut size, 1);
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let count = data[0] as usize;
        if count > (data.len() - 1) * 4 / size_of::<MIB_IPADDRROW_XP>() {
            return Err(problem("本机网络地址发生变化，请重试"));
        }
        let rows = std::slice::from_raw_parts(data.as_ptr().add(1).cast::<MIB_IPADDRROW_XP>(), count);
        let mut local = Vec::new();
        for row in rows {
            let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
            let mask = Ipv4Addr::from(row.dwMask.to_ne_bytes());
            if ip.is_private() && (8..=30).contains(&u32::from(mask).leading_ones()) && !local.contains(&(ip, mask)) {
                local.push((ip, mask))
            }
        }
        if local.is_empty() {
            return Err(problem("请先连接有私有 IPv4 地址的 Wi-Fi 或有线网络"));
        }
        Ok(local)
    }
}

fn validate(list: &[(String, u64)]) -> io::Result<u64> {
    if list.is_empty() || list.len() > 64 {
        return Err(problem("每次可以传输 1 至 64 个文件"));
    }
    let mut names = std::collections::HashSet::new();
    let mut total = 0u64;
    for (name, size) in list {
        let key = name.to_lowercase();
        if !batch::safe_name(name)
            || name.trim() != name
            || name.encode_utf16().count() > 180
            || name.contains([
                '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}',
                '\u{2069}', '\u{200b}', '\u{200e}', '\u{200f}', '\u{feff}',
            ])
            || matches!(key.as_str(), "desktop.ini" | "autorun.inf")
            || !names.insert(key)
        {
            return Err(problem("文件名重复、含有不可见字符或不适合接收，请先改名"));
        }
        total = total
            .checked_add(*size)
            .filter(|n| *n <= 4 * 1024 * 1024 * 1024)
            .ok_or_else(|| problem("单次合计不能超过 4 GiB"))?;
    }
    Ok(total)
}

#[cfg(windows)]
fn local_path(path: &Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(problem("请使用本地磁盘的绝对路径"));
    };
    let Prefix::Disk(drive) = prefix.kind() else { return Err(problem("不支持共享目录或设备路径")) };
    let root = wide(&format!("{}:\\", drive as char));
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) || parts.next() != Some(Component::RootDir) {
        return Err(problem("请选择本机磁盘上的文件或文件夹"));
    }
    let mut current = PathBuf::from(format!("{}:\\", drive as char));
    for part in parts {
        if !matches!(part, Component::Normal(_)) {
            return Err(problem("路径中不能有上级目录"));
        }
        current.push(part);
        ordinary(&current)?;
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn local_path(path: &Path) -> io::Result<()> {
    crate::files::local_entry(path).map(|_| ())
}

/// 清单与最后修改时间在同一次文件检查中取得，时间只在本机比对，绝不传给对方。
fn manifest(paths: &[PathBuf]) -> io::Result<(Manifest, Vec<SystemTime>)> {
    let mut modified = Vec::new();
    let mut list = Vec::new();
    for path in paths {
        local_path(path)?;
        let meta = ordinary(path)?;
        if !meta.is_file() {
            return Err(problem("仅支持普通文件，可用文件中转站将文件夹打包为 ZIP"));
        }
        let name = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| problem("文件名无法显示"))?;
        list.push((name.to_owned(), meta.len()));
        modified.push(meta.modified()?);
    }
    validate(&list)?;
    Ok((list, modified))
}

enum Role {
    Send(SocketAddr, Vec<PathBuf>, Manifest, Vec<SystemTime>),
    Receive(TcpListener, Local),
}
enum Event {
    Code(String),
    Offer(Manifest),
    Sending,
    Done(Option<PathBuf>),
    Error(String),
}
enum Decision {
    Match,
    Save(PathBuf),
}

#[derive(Default)]
struct Control {
    cancel: AtomicBool,
    progress: AtomicU64,
}
impl Control {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(problem("传输已取消"))
        } else {
            Ok(())
        }
    }
}

struct Link {
    tx: Sender<Decision>,
    rx: Receiver<Event>,
    state: Arc<Control>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Link {
    fn start(role: Role) -> io::Result<Self> {
        let state = Arc::new(Control::default());
        let control = state.clone();
        let (tx, decisions) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let worker = thread::Builder::new().name("local-transfer".into()).spawn(move || {
            let result = exchange(role, &control, &events, &decisions);
            let message = match result {
                Ok(dir) => Event::Done(dir),
                Err(err) => Event::Error(match err.kind() {
                    io::ErrorKind::ConnectionReset
                    | io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::BrokenPipe => "对方拒绝或已断开，传输未完成".into(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "连接超时，请重新配对".into(),
                    _ => err.to_string(),
                }),
            };
            let _ = events.send(message);
        })?;
        Ok(Self { tx, rx, state, worker: Some(worker) })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.state.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn decision(rx: &Receiver<Decision>, state: &Control, timeout: Duration) -> io::Result<Decision> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        state.check()?;
        match rx.recv_timeout(Duration::from_millis(100).min(timeout.saturating_sub(start.elapsed()))) {
            Ok(d) => return Ok(d),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    Err(problem("确认已过期，请重新开启传输"))
}

/// 每次阻塞不超过约 200 毫秒。保留已处理的字节数，在消息边界内响应取消和总时限。
fn wire_io(
    s: &mut TcpStream,
    state: &Control,
    timeout: Duration,
    mut op: impl FnMut(&mut TcpStream, usize) -> io::Result<usize>,
    len: usize,
) -> io::Result<()> {
    let start = Instant::now();
    let mut used = 0;
    while used < len {
        state.check()?;
        if start.elapsed() >= timeout {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        match op(s, used) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(n) => used += n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
fn wire_send(s: &mut TcpStream, data: &[u8], state: &Control) -> io::Result<()> {
    let n = u16::try_from(data.len()).map_err(|_| problem("消息过大"))?;
    for part in [&n.to_be_bytes()[..], data] {
        wire_io(s, state, Duration::from_secs(20), |s, i| s.write(&part[i..]), part.len())?;
    }
    Ok(())
}
fn wire_read(s: &mut TcpStream, buf: &mut [u8], state: &Control, wait: Duration) -> io::Result<usize> {
    let mut prefix = [0; 2];
    wire_io(s, state, wait, |s, i| s.read(&mut prefix[i..]), 2)?;
    let n = u16::from_be_bytes(prefix) as usize;
    if n == 0 || n > buf.len() {
        return Err(problem("消息长度不符"));
    }
    wire_io(s, state, Duration::from_secs(20), |s, i| s.read(&mut buf[i..n]), n)?;
    Ok(n)
}

/// 遵循 snow 的 XX 握手流程。每次建立独立密钥，只把本次握手摘要展示给两端用户比对。
struct Pipe<'a> {
    state: &'a Control,
    wait: Duration,
    stream: TcpStream,
    noise: snow::TransportState,
    cipher: Vec<u8>,
    clear: Vec<u8>,
}
fn noise_error(_: snow::Error) -> io::Error {
    problem("加密连接未建立或数据校验未通过")
}
impl<'a> Pipe<'a> {
    fn pair(mut stream: TcpStream, sender: bool, state: &'a Control) -> io::Result<(Self, String)> {
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(Duration::from_millis(200)))?;
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        let params = "Noise_XX_25519_ChaChaPoly_SHA256".parse().map_err(noise_error)?;
        let builder = snow::Builder::new(params).prologue(b"ClothesRack / local transfer / 1").map_err(noise_error)?;
        let keys = builder.generate_keypair().map_err(noise_error)?;
        let builder = builder.local_private_key(&keys.private).map_err(noise_error)?;
        let mut hs = if sender { builder.build_initiator() } else { builder.build_responder() }.map_err(noise_error)?;
        let mut buf = [0; 1024];
        let mut plain = [0; 1024];
        while !hs.is_handshake_finished() {
            if hs.is_my_turn() {
                let n = hs.write_message(&[], &mut buf).map_err(noise_error)?;
                wire_send(&mut stream, &buf[..n], state)?;
            } else {
                let n = wire_read(&mut stream, &mut buf, state, Duration::from_secs(12))?;
                if hs.read_message(&buf[..n], &mut plain).map_err(noise_error)? != 0 {
                    return Err(problem("配对格式无效"));
                }
            }
        }
        let code = hs.get_handshake_hash()[..16]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| format!("{:02X}{:02X}", v[0], v[1]))
            .collect::<Vec<_>>()
            .join(" ");
        let noise = hs.into_transport_mode().map_err(noise_error)?;
        Ok((
            Self {
                state,
                wait: WAIT + Duration::from_secs(10),
                stream,
                noise,
                cipher: vec![0; 65535],
                clear: vec![0; 65535],
            },
            code,
        ))
    }
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let n = self.noise.write_message(bytes, &mut self.cipher).map_err(noise_error)?;
        wire_send(&mut self.stream, &self.cipher[..n], self.state)
    }
    fn read(&mut self) -> io::Result<&[u8]> {
        let n = wire_read(&mut self.stream, &mut self.cipher, self.state, self.wait)?;
        let size = self.noise.read_message(&self.cipher[..n], &mut self.clear).map_err(noise_error)?;
        Ok(&self.clear[..size])
    }
    fn require(&mut self, expected: &[u8]) -> io::Result<()> {
        if self.read()? != expected {
            return Err(problem("对方没有确认，已停止"));
        }
        Ok(())
    }
}

fn accept(listener: TcpListener, local: Local, state: &Control, timeout: Duration) -> io::Result<TcpStream> {
    listener.set_nonblocking(true)?;
    let since = Instant::now();
    while since.elapsed() < timeout {
        state.check()?;
        match listener.accept() {
            Ok((s, SocketAddr::V4(peer)))
                if on_lan(local, *peer.ip()) || local.0.is_loopback() && peer.ip().is_loopback() =>
            {
                s.set_nonblocking(false)?;
                return Ok(s);
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(80)),
            Err(e) => return Err(e),
        }
    }
    Err(problem("2 分钟内没有配对，接收已关闭"))
}

/// 交给 Windows 附件管理器执行本机策略。不把对方地址声明为可信站点。
#[cfg(windows)]
fn check_attachment(path: &Path, len: u64) -> io::Result<()> {
    use windows::{
        core::PCWSTR,
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{AttachmentServices, IAttachmentExecute},
        },
    };
    let check = || -> io::Result<()> {
        let meta = ordinary(path)?;
        if meta.is_file() && meta.len() == len {
            Ok(())
        } else {
            Err(problem("接收内容已变化，停止交付"))
        }
    };
    check()?;
    let local = wide(&path.to_string_lossy());
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|_| problem("无法初始化系统附件检查"))?;
        let result = (|| -> windows::core::Result<()> {
            let manager: IAttachmentExecute = CoCreateInstance(&AttachmentServices, None, CLSCTX_INPROC_SERVER)?;
            manager.SetLocalPath(PCWSTR(local.as_ptr()))?;
            manager.Save()
        })();
        CoUninitialize();
        result.map_err(|e| problem(&format!("系统附件检查未通过 ({:08X})，已停止接收", e.code().0)))?;
    }
    check()
}

/// 接收端在配对和清单确认之后才创建新目录。只清理本次创建的文件，拒绝重解析点和自动运行名称。
fn receive(pipe: &mut Pipe, base: &Path, list: &Manifest, control: &Control) -> io::Result<PathBuf> {
    let total = validate(list)?;
    local_path(base)?;
    if !ordinary(base)?.is_dir() {
        return Err(problem("接收位置不是文件夹"));
    }
    #[cfg(windows)]
    let available = {
        let mut available = 0;
        if unsafe {
            GetDiskFreeSpaceExW(wide(&base.to_string_lossy()).as_ptr(), &mut available, null_mut(), null_mut())
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        available
    };
    #[cfg(target_os = "macos")]
    let available = crate::macos::space(base)?;
    if available < total + 8 * 1024 * 1024 {
        return Err(problem("保存位置空间不足"));
    }
    let id = now();
    let dest = base.join(format!("晾衣架接收-{id}"));
    let stage = base.join(format!(".rack-incoming-{id}-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let mut created = Vec::new();
    let result = (|| {
        control.check()?;
        pipe.send(b"receive")?;
        pipe.wait = Duration::from_secs(20);
        for (i, (name, size)) in list.iter().enumerate() {
            control.check()?;
            local_path(&stage)?;
            let temp = stage.join(format!(".rack-{id}-{i}.part"));
            #[cfg(windows)]
            let mut file = fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&temp)?;
            #[cfg(target_os = "macos")]
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
            created.push(temp);
            let mut left = *size;
            while left > 0 {
                control.check()?;
                let bytes = pipe.read()?;
                if bytes.is_empty() || bytes.len() as u64 > left || bytes.len() > BLOCK {
                    return Err(problem("接收内容长度与清单不符"));
                }
                file.write_all(bytes)?;
                left -= bytes.len() as u64;
                control.progress.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            }
            file.sync_all()?;
            drop(file);
            let path = stage.join(name);
            local_path(&stage)?;
            let temp = created.last_mut().unwrap();
            batch::move_new(&temp.to_string_lossy(), &path.to_string_lossy())?;
            *temp = path;
            check_attachment(temp, *size)?;
        }
        pipe.require(b"finished")?;
        control.check()?;
        local_path(&stage)?;
        batch::move_new(&stage.to_string_lossy(), &dest.to_string_lossy())
    })();
    if let Err(err) = result {
        if local_path(&stage).is_ok() {
            for path in created {
                let _ = fs::remove_file(path);
            }
            if fs::remove_dir(&stage).is_err() {
                return Err(problem("接收中断，临时目录未完全清理，请检查所选位置"));
            }
        }
        return Err(err);
    }
    // 目录提交后即为完整文件。最后回执发送失败也不回滚已经交付的内容。
    let _ = pipe.send(b"saved");
    Ok(dest)
}

fn exchange(
    role: Role,
    state: &Control,
    events: &Sender<Event>,
    replies: &Receiver<Decision>,
) -> io::Result<Option<PathBuf>> {
    state.check()?;
    let (stream, files) = match role {
        Role::Send(addr, paths, expected, modified) => {
            let mut connected = None;
            for _ in 0..5 {
                state.check()?;
                match TcpStream::connect_timeout(&addr, Duration::from_millis(750)) {
                    Ok(s) => {
                        connected = Some(s);
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(e) => return Err(e),
                }
            }
            (connected.ok_or_else(|| problem("连接超时，请核对接收地址和本地网络"))?, Some((paths, expected, modified)))
        }
        Role::Receive(listener, local) => (accept(listener, local, state, WAIT)?, None),
    };
    state.check()?;
    let (mut pipe, code) = Pipe::pair(stream, files.is_some(), state)?;
    events.send(Event::Code(code)).map_err(|_| problem("工具已关闭"))?;
    if !matches!(decision(replies, state, WAIT)?, Decision::Match) {
        return Err(problem("请先核对双方的配对码"));
    }
    state.check()?;
    pipe.send(b"match")?;
    pipe.require(b"match")?;
    if let Some((paths, expected, modified)) = files {
        let (list, times) = manifest(&paths)?;
        if list != expected || times != modified {
            return Err(problem("发送文件已变化，请重新选择"));
        }
        let packed = serde_json::to_vec(&list)?;
        if packed.len() > BLOCK {
            return Err(problem("文件名总长度过长，请分次传输"));
        }
        pipe.send(&packed)?;
        pipe.require(b"receive")?;
        events.send(Event::Sending).map_err(|_| problem("工具已关闭"))?;
        pipe.wait = Duration::from_secs(30);
        let mut block = vec![0; BLOCK];
        for ((path, (_, size)), stamp) in paths.iter().zip(&list).zip(&times) {
            state.check()?;
            local_path(path)?;
            #[cfg(windows)]
            let mut source = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path)?;
            #[cfg(target_os = "macos")]
            let mut source = fs::OpenOptions::new().read(true).open(path)?;
            let meta = source.metadata()?;
            if !meta.is_file() || meta.len() != *size || meta.modified()? != *stamp {
                return Err(problem("发送文件已变化，请重新选择"));
            }
            let mut left = *size;
            while left > 0 {
                state.check()?;
                let n = left.min(BLOCK as u64) as usize;
                source.read_exact(&mut block[..n])?;
                pipe.send(&block[..n])?;
                left -= n as u64;
                state.progress.fetch_add(n as u64, Ordering::Relaxed);
            }
        }
        pipe.send(b"finished")?;
        pipe.require(b"saved").map_err(|_| problem("未收到完成回执，请与对方核对后再重试"))?;
        Ok(None)
    } else {
        let bytes = pipe.read()?;
        if bytes.len() > BLOCK {
            return Err(problem("文件清单超过限制"));
        }
        let list: Manifest = serde_json::from_slice(bytes).map_err(|_| problem("文件清单无效"))?;
        validate(&list)?;
        events.send(Event::Offer(list.clone())).map_err(|_| problem("工具已关闭"))?;
        let Decision::Save(folder) = decision(replies, state, WAIT)? else { return Err(problem("未确认接收")) };
        receive(&mut pipe, &folder, &list, state).map(Some)
    }
}

/// 独立工具窗口只持有当前一次传输。接收需在接收页主动点开，切换标签不创建新连接。
#[derive(Default)]
pub(super) struct Panel {
    link: Option<Link>,
    paths: Vec<PathBuf>,
    outgoing: Manifest,
    modified: Vec<SystemTime>,
    incoming: Manifest,
    caption: String,
    address: String,
    code: String,
    confirmed: bool,
    receiving: bool,
    offered: bool,
    folder: Option<PathBuf>,
    invalid: bool,
    progress: u64,
    started: Option<Instant>,
}
impl Panel {
    pub(super) fn active(&self) -> bool {
        self.link.is_some()
    }
    fn transfer_started(&mut self) {
        self.code.clear();
        self.offered = false;
        self.started = None;
        self.caption = if self.receiving {
            "正在接收文件，完成后才交付新文件夹"
        } else {
            "正在加密发送文件"
        }
        .into();
    }
    fn stop(&mut self, reason: &str, error: bool) {
        self.link = None;
        self.started = None;
        self.address.clear();
        self.code.clear();
        self.caption = reason.into();
        self.confirmed = false;
        self.offered = false;
        self.invalid = error;
    }
    fn begin(&mut self, role: Role, addr: SocketAddr) -> io::Result<()> {
        if self.active() {
            return Err(problem("请先结束当前传输"));
        }
        let receiving = matches!(role, Role::Receive(..));
        // 工作线程启动成功后再切换角色，避免启动失败时清掉原来的发送清单。
        let link = Link::start(role)?;
        if receiving {
            self.paths.clear();
            self.outgoing.clear();
            self.modified.clear();
        }
        self.receiving = receiving;
        self.link = Some(link);
        self.started = Some(Instant::now());
        self.folder = None;
        self.progress = 0;
        self.invalid = false;
        self.code.clear();
        self.incoming.clear();
        self.address = addr.to_string();
        self.caption = if self.receiving {
            "等待对方连接 · 本次仅接收一台设备"
        } else {
            "正在连接 · 尚未发送文件名"
        }
        .into();
        Ok(())
    }
    fn decide(&self, decision: Decision) -> io::Result<()> {
        self.link
            .as_ref()
            .ok_or_else(|| problem("传输已结束"))?
            .tx
            .send(decision)
            .map_err(|_| problem("连接已过期，请重新开启"))
    }
    pub(super) fn pending_files(&self) -> Vec<String> {
        self.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect()
    }
    fn list(&self) -> &Manifest {
        if self.receiving {
            &self.incoming
        } else {
            &self.outgoing
        }
    }
    fn queued(&self) -> String {
        self.list().iter().map(|(name, size)| format!("{name}    {}", size_label(*size))).collect::<Vec<_>>().join("\n")
    }
    fn add(&mut self, files: Vec<String>) -> io::Result<()> {
        if self.active() {
            return Err(problem("请先结束进行中的传输"));
        }
        if files.is_empty() {
            return Ok(());
        }
        let mut paths = self.paths.clone();
        for file in files {
            let path = PathBuf::from(file);
            if !paths.contains(&path) {
                paths.push(path)
            }
            if paths.len() > 64 {
                return Err(problem("一次最多发送 64 个文件"));
            }
        }
        (self.outgoing, self.modified) = manifest(&paths)?;
        self.paths = paths;
        self.receiving = false;
        self.folder = None;
        self.invalid = false;
        self.caption = "清单仅在本机可见，填写对方的接收地址后连接".into();
        Ok(())
    }
}
fn size_label(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.2} MiB", n as f64 / 1048576.)
    }
}
impl Toolbox {
    pub(super) fn lan_files(&mut self, files: Vec<String>) -> io::Result<()> {
        self.lan.add(files)?;
        self.draft.result = self.lan.queued();
        self.show_output();
        Ok(())
    }
    pub(super) fn poll_lan(&mut self) -> bool {
        let Some(link) = self.lan.link.as_ref() else {
            self.timer(TIMER, 0);
            return false;
        };
        let received = link.state.progress.load(Ordering::Relaxed);
        let changed = received != self.lan.progress;
        self.lan.progress = received;
        let event = link.rx.try_recv();
        match event {
            Ok(Event::Code(code)) => {
                self.lan.code = code;
                self.lan.started = Some(Instant::now());
                self.lan.caption = "请与对方逐组核对下方配对码，任一组不同请立即取消".into();
            }
            Ok(Event::Offer(list)) => {
                self.lan.incoming = list;
                self.lan.started = Some(Instant::now());
                self.lan.caption = "对方请求发送文件，请核对右侧文件名和大小".into();
                self.lan.offered = true;
                self.lan.code.clear();
                if self.selected == Some(128) {
                    self.draft.result = self.lan.queued();
                    self.show_output();
                } else if let Some(d) = self.drafts.get_mut(&128) {
                    d.result = self.lan.queued();
                }
            }
            Ok(Event::Sending) => self.lan.transfer_started(),
            Ok(Event::Done(dir)) => {
                self.lan.stop(
                    if dir.is_some() {
                        "已保存到新文件夹 · 请核对来源后再打开"
                    } else {
                        "发送完成 · 对方已确认保存"
                    },
                    false,
                );
                self.lan.folder = dir;
            }
            Ok(Event::Error(msg)) => self.lan.stop(&msg, true),
            Err(mpsc::TryRecvError::Disconnected) => self.lan.stop("传输已中断，请重新配对", true),
            Err(mpsc::TryRecvError::Empty) => {
                if changed {
                    self.lan.started = None;
                }
                return self.selected == Some(128) && (changed || self.lan.started.is_some());
            }
        }
        if !self.lan.active() {
            self.timer(TIMER, 0);
        }
        true
    }

    pub(super) fn lan_action(&mut self, a: Action, root: &Path) -> io::Result<()> {
        if self.lan.active() && !matches!(a, Action::Cancel | Action::Lan(2..=4)) {
            return Err(problem("已有进行中的传输"));
        }
        match a {
            Action::Open | Action::OpenOther => self.lan_files(choose_many(false)?)?,
            Action::RemoveFile if !self.lan.paths.is_empty() => {
                // 按 UTF-16 光标定位原始行，长文件名在窗口内自动折行也不会误删相邻清单项。
                let mut start = 0u32;
                unsafe {
                    SendMessageW(self.edit[OUTPUT], 0xb0, (&mut start as *mut u32) as usize, 0);
                }
                let mut limit = 0;
                let row = self
                    .draft
                    .result
                    .lines()
                    .position(|line| {
                        limit += line.encode_utf16().count() + if self.rich.is_null() { 2 } else { 1 };
                        (start as usize) < limit
                    })
                    .filter(|&index| index < self.lan.paths.len())
                    .ok_or_else(|| problem("请先点击要移除的文件"))?;
                self.lan.paths.remove(row);
                self.lan.outgoing.remove(row);
                self.lan.modified.remove(row);
                self.lan.caption = "已从清单移除，原文件保留".into();
                self.lan.invalid = false;
                self.draft.result = self.lan.queued();
                self.show_output();
            }
            Action::Clear => {
                self.lan = Panel::default();
                self.draft.result.clear();
                self.show_output();
            }
            Action::Lan(0) => {
                let ips = interfaces()?;
                let labels = ips.iter().map(|(ip, _)| ip.to_string()).collect::<Vec<_>>();
                let id = if ips.len() == 1 {
                    1
                } else {
                    popup(
                        self.h,
                        &labels
                            .iter()
                            .enumerate()
                            .map(|(i, name)| (i as u32 + 1, name.as_str(), false))
                            .collect::<Vec<_>>(),
                    )
                };
                if id == 0 {
                    return Ok(());
                }
                let addr = ips[id as usize - 1];
                if !confirm(&format!(
                    "在 {} 开启 2 分钟的单次接收？{}\n\n仅限同一子网，需要两端核对配对码。请只在可信网络上使用。",
                    addr.0,
                    if self.lan.paths.is_empty() { "" } else { "\n将清空待发送清单，保留原文件。" }
                )) {
                    return Ok(());
                }
                let listener = TcpListener::bind((addr.0, 0))?;
                let endpoint = listener.local_addr()?;
                self.lan.begin(Role::Receive(listener, addr), endpoint)?;
                self.draft.result.clear();
                self.show_output();
            }
            Action::Run | Action::Lan(1) => {
                if self.lan.paths.is_empty() {
                    return Err(problem("先选择或拖入文件，再填写对方地址"));
                }
                let Some(raw) = input("输入接收端显示的地址和端口，例如 192.168.1.8:52300", "", false)
                else {
                    return Ok(());
                };
                let addr = raw.trim().parse::<SocketAddrV4>().map_err(|_| problem("请填写完整 IPv4 地址和端口"))?;
                let ips = interfaces()?;
                if addr.port() < 1024
                    || !ips.iter().any(|&it| on_lan(it, *addr.ip()))
                    || ips.iter().any(|it| it.0 == *addr.ip())
                {
                    return Err(problem("请选择同一局域网子网内另一台设备的接收地址"));
                }
                let (list, modified) = manifest(&self.lan.paths)?;
                if list != self.lan.outgoing || modified != self.lan.modified {
                    return Err(problem("发送文件已变化，请重新选择"));
                }
                self.lan.begin(Role::Send(addr.into(), self.lan.paths.clone(), list, modified), addr.into())?;
                self.draft.result = self.lan.queued();
                self.show_output();
            }
            Action::Lan(2) if !self.lan.code.is_empty() && !self.lan.confirmed => {
                self.lan.decide(Decision::Match)?;
                self.lan.confirmed = true;
                self.lan.started = None;
                self.lan.caption = if self.lan.receiving {
                    "已确认，等待对方核对并发来清单"
                } else {
                    "等待对方核对并同意接收"
                }
                .into();
            }
            Action::Lan(3) if self.lan.offered => {
                let Some(dir) = select_directory("确认接收 · 将在选定位置新建文件夹") else {
                    return Ok(());
                };
                if !confirm(&format!(
                    "接收这 {} 个文件（{}）到新文件夹？\n\n{}\n\n请勿打开来历不明的文件。",
                    self.lan.incoming.len(),
                    size_label(validate(&self.lan.incoming)?),
                    dir
                )) {
                    return Ok(());
                }
                self.lan.decide(Decision::Save(dir.into()))?;
                self.lan.transfer_started();
            }
            Action::Lan(4)
                if self.lan.active() && self.lan.receiving && self.lan.code.is_empty() && !self.lan.confirmed =>
            {
                if !copy_text(self.h, &self.lan.address) {
                    return Err(problem("无法复制地址"));
                }
                self.lan.caption = "接收地址已复制，等待连接".into()
            }
            Action::OpenFolder => {
                if let Some(path) = self.lan.folder.as_ref().filter(|p| p.is_dir()) {
                    if !shell(&path.to_string_lossy(), None) {
                        return Err(problem("无法打开保存位置"));
                    }
                }
            }
            Action::Cancel => {
                self.lan.stop("已取消 · 连接已关闭", false);
                self.timer(TIMER, 0);
            }
            _ => return Ok(()),
        }
        if self.lan.active() && !self.timer(TIMER, 200) {
            self.lan.stop("无法启动状态刷新，连接已关闭", true)
        }
        records::log(root, &format!("局域网传输 操作={a:?} 活动={} 接收={}", self.lan.active(), self.lan.receiving));
        self.info("", false);
        self.render()
    }

    pub(super) fn lan_page(&mut self, c: &mut Canvas, area: Area, fields: &mut [Area; COUNT]) {
        let (x, w, h) = (area.x, area.w, area.h);
        let left = (w * 49 / 100).clamp(344, 580);
        let right = x + left + 16;
        let width = w - left - 16;
        let bottom = h - 58;
        let active = self.lan.active();
        let busy = self.lan.receiving;
        let total = self.lan.list().iter().map(|v| v.1).sum::<u64>();
        let count = self.lan.list().len();
        let action_y = bottom - 64;
        for box_ in [rect(x, 106, left, bottom - 106), rect(right, 106, width, bottom - 106)] {
            c.rounded(box_, 14, HAIR);
            c.rounded(box_.inset(1), 13, WHITE)
        }
        let inner = x + 22;
        let cw = left - 44;
        c.rounded(rect(inner, 128, 42, 42), 12, PALE);
        icons::icon(c, 128, rect(inner, 128, 42, 42), BLUE);
        let heading = if active {
            if busy {
                "接收文件"
            } else {
                "发送文件"
            }
        } else if self.lan.folder.is_some() {
            "接收完成"
        } else {
            "与附近电脑互传"
        };
        c.text(heading, rect(inner + 54, 124, cw - 54, 28), 18, INK, true, false);
        c.text(
            if active { "仅限本次会话" } else { "接收已关闭" },
            rect(inner + 54, 152, cw - 54, 23),
            12,
            MUTED,
            false,
            false,
        );
        c.fill(rect(inner, 189, cw, 1), HAIR);
        let row = ((action_y - 219) / 3).clamp(52, 88);
        if !active {
            for (i, (title, hint)) in [
                ("在接收端开启接收", "同一子网，2 分钟内等待一台设备。"),
                ("在发送端选文件并连接", "直接拖入文件，输入对方显示的地址。"),
                ("双方核对配对码", "确认一致才分享清单，接收前可拒绝。"),
            ]
            .iter()
            .enumerate()
            {
                let y = 200 + i as i32 * row;
                c.rounded(rect(inner, y + 9, 24, 24), 12, PALE);
                c.text(&(i + 1).to_string(), rect(inner, y + 9, 24, 24), 12, BLUE, true, true);
                c.text(title, rect(inner + 35, y, cw - 35, 23), 14, INK, true, false);
                c.text(hint, rect(inner + 35, y + 23, cw - 35, 21), 12, MUTED, false, false);
            }
            let half = (cw - 10) / 2;
            self.button(c, rect(inner, action_y, half, 38), "开启接收", Action::Lan(0), false);
            self.button(
                c,
                rect(inner + half + 10, action_y, half, 38),
                if self.lan.paths.is_empty() { "选择文件发送" } else { "连接接收端" },
                if self.lan.paths.is_empty() { Action::Open } else { Action::Lan(1) },
                true,
            );
        } else {
            let show_code = !self.lan.code.is_empty();
            let waiting = busy && !self.lan.confirmed && !show_code;
            c.text(
                if show_code {
                    "本次配对码"
                } else if waiting {
                    "将地址告诉发送方"
                } else if self.lan.offered {
                    "等待接收确认"
                } else {
                    "传输进度"
                },
                rect(inner, 204, cw, 26),
                14,
                MUTED,
                true,
                false,
            );
            c.rounded(rect(inner, 237, cw, 80), 11, PALE);
            if show_code {
                for (i, part) in self.lan.code.split_whitespace().collect::<Vec<_>>().chunks(4).enumerate() {
                    c.literal(&part.join("  "), rect(inner, 242 + i as i32 * 35, cw, 35), 20, BLUE, true, true)
                }
            } else if waiting {
                c.literal(&self.lan.address, rect(inner, 250, cw, 50), 19, BLUE, true, true)
            } else {
                c.text(
                    &format!("{} / {}", size_label(self.lan.progress), size_label(total)),
                    rect(inner, 243, cw, 34),
                    15,
                    INK,
                    true,
                    true,
                );
                c.rounded(rect(inner + 16, 286, cw - 32, 7), 3, HAIR);
                let filled = (self.lan.progress.min(total) * (cw - 32) as u64 / total.max(1)) as i32;
                if filled > 0 {
                    c.rounded(rect(inner + 16, 286, filled, 7), 3, BLUE)
                }
            }
            if let Some(start) = self.lan.started {
                let remaining = WAIT.as_secs().saturating_sub(start.elapsed().as_secs());
                c.text(&format!("等待确认  {remaining} 秒"), rect(inner, 327, cw, 29), 13, MUTED, false, true)
            }
            self.button(c, rect(inner, action_y, 94, 38), "取消", Action::Cancel, false);
            let action = rect(inner + 106, action_y, cw - 106, 38);
            if waiting {
                self.button(c, action, "复制接收地址", Action::Lan(4), true)
            } else if show_code && !self.lan.confirmed {
                self.button(c, action, "配对码一致", Action::Lan(2), true)
            } else if self.lan.offered {
                self.button(c, action, "选择位置并接收", Action::Lan(3), true)
            }
        }
        c.text(&format!("文件清单   {count}"), rect(right + 17, 120, width - 155, 33), 15, INK, true, false);
        if !active {
            if self.lan.folder.is_some() {
                self.button(c, rect(right + width - 138, 120, 122, 32), "打开保存位置", Action::OpenFolder, false)
            } else {
                if count != 0 {
                    self.link(c, rect(right + width - 154, 120, 53, 32), "清空", Action::Clear);
                }
                self.button(c, rect(right + width - 101, 120, 86, 32), "添加文件", Action::OpenOther, false)
            }
        }
        c.fill(rect(right + 1, 164, width - 2, 1), HAIR);
        if count == 0 {
            let mid = (bottom + 164) / 2 - 31;
            c.rounded(rect(right + 15, 179, width - 30, bottom - 245), 10, PALE);
            c.text(
                if active { "等待配对" } else { "拖入或选择文件" },
                rect(right + 15, mid - 18, width - 30, 36),
                17,
                BLUE,
                true,
                true,
            );
            c.text("最多 64 个文件，合计 4 GiB", rect(right + 15, mid + 23, width - 30, 26), 13, MUTED, false, true);
            if !active {
                self.hits.push((rect(right + 15, 179, width - 30, bottom - 245), Action::OpenOther))
            }
        } else {
            fields[OUTPUT] = rect(right + 16, 179, width - 32, bottom - 245)
        }
        let msg = if count > 0 {
            let tip = lang::label(if busy { "保留已有文件" } else { "文件夹请先打包" });
            format!("{}  ·  {tip}", size_label(total))
        } else {
            "仅共享文件名与内容，不共享原路径".into()
        };
        let remove = !active && !self.lan.paths.is_empty();
        if remove {
            self.link(c, rect(right + width - 123, bottom - 48, 106, 32), "移除当前行", Action::RemoveFile);
        }
        c.text(&msg, rect(right + 16, bottom - 51, width - if remove { 140 } else { 32 }, 39), 13, MUTED, false, false);
        let note = if self.draft.invalid {
            &self.draft.status
        } else if self.lan.caption.is_empty() {
            "默认关闭 · 本机直连，不扫描设备。请在可信的局域网内使用。"
        } else {
            &self.lan.caption
        };
        c.text(
            note,
            rect(x, h - 51, w, 44),
            14,
            if self.draft.invalid || self.lan.invalid { paint::RED } else { MUTED },
            false,
            false,
        )
    }
}

/// 两个独立原生窗口和真实回环套接字走完整配对流程。只接收本次生成的样图，不触碰系统剪贴板。
pub(super) fn verify_windows(sender: &mut Toolbox, root: &Path) -> io::Result<()> {
    use crate::verify::assert_ok;
    let keep = sender.lan.paths.clone();
    let removed = root.join("工具-截图转表格.png");
    sender.lan_files(vec![removed.to_string_lossy().into_owned()])?;
    sender.render()?;
    assert_ok(sender.hits.iter().any(|(_, a)| *a == Action::RemoveFile), "发送清单不能移除误选文件")?;
    let last = sender.draft.result.encode_utf16().count() - 1;
    unsafe {
        SendMessageW(sender.edit[OUTPUT], EM_SEL, last, last as isize);
    }
    sender.lan_action(Action::RemoveFile, root)?;
    assert_ok(
        sender.lan.paths == keep
            && sender.lan.outgoing.len() == 1
            && sender.lan.modified.len() == 1
            && removed.is_file(),
        "取下发送清单中的文件影响了其他文件或原件",
    )?;
    let mut receiver = Toolbox::new(null_mut(), &State::default(), true)?;
    receiver.select(Some(128));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let endpoint = listener.local_addr()?;
    receiver.lan.begin(Role::Receive(listener, (Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0))), endpoint)?;
    let send = Role::Send(endpoint, sender.lan.paths.clone(), sender.lan.outgoing.clone(), sender.lan.modified.clone());
    sender.lan.begin(send, endpoint)?;
    let until = Instant::now() + Duration::from_secs(24);
    while sender.lan.code.is_empty() || receiver.lan.code.is_empty() {
        if !sender.lan.active() || !receiver.lan.active() || Instant::now() >= until {
            return Err(problem("配对未成功"));
        }
        sender.poll_lan();
        receiver.poll_lan();
        thread::sleep(Duration::from_millis(10));
    }
    assert_ok(sender.lan.code == receiver.lan.code && receiver.lan.incoming.is_empty(), "配对不一致或提前发送文件名")?;
    assert_ok(sender.writing_files() && receiver.writing_files(), "双方配对时未保护退出")?;
    assert_ok(sender.lan_action(Action::RemoveFile, root).is_err() && sender.lan.paths == keep, "传输中不能更改清单")?;
    for window in [&mut *sender, &mut receiver] {
        window.render()?;
        assert_ok(window.hits.iter().any(|(_, a)| *a == Action::Lan(2)), "未显示配对确认按钮")?;
        window.lan_action(Action::Lan(2), root)?;
    }
    receiver.select(Some(21));
    while !receiver.lan.offered && receiver.lan.active() && Instant::now() < until {
        receiver.poll_lan();
        thread::sleep(Duration::from_millis(10))
    }
    receiver.select(Some(128));
    receiver.render()?;
    assert_ok(
        receiver.hits.iter().any(|(_, a)| *a == Action::Lan(3)) && receiver.draft.result == sender.draft.result,
        "后台接收清单与发送端不符",
    )?;
    receiver.snapshot(&root.join("工具-接收确认.png"))?;
    receiver.lan.decide(Decision::Save(root.into()))?;
    receiver.lan.transfer_started();
    while (sender.lan.active() || receiver.lan.active()) && Instant::now() < until {
        sender.poll_lan();
        receiver.poll_lan();
        thread::sleep(Duration::from_millis(12));
    }
    let folder = receiver.lan.folder.as_ref().ok_or_else(|| problem(&receiver.lan.caption))?;
    assert_ok(
        !sender.lan.active()
            && !sender.lan.invalid
            && !receiver.lan.active()
            && !receiver.lan.invalid
            && fs::read(folder.join("工具-局域网传输.png"))? == fs::read(root.join("工具-局域网传输.png"))?,
        "接收回执或原件核对失败",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn allow_only_one_local_subnet_and_unambiguous_file_names() {
        let local = (Ipv4Addr::new(192, 168, 51, 9), Ipv4Addr::new(255, 255, 255, 0));
        let addr = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        assert!(on_lan(local, addr("192.168.51.41")));
        for other in ["192.168.50.1", "192.168.51.0", "192.168.51.255", "192.168.51.9", "1.1.1.1", "127.0.0.1"] {
            assert!(!on_lan(local, addr(other)));
        }
        assert!(!on_lan((local.0, Ipv4Addr::UNSPECIFIED), addr("10.0.0.9")));
        for name in [
            "NUL.txt",
            "../图.png",
            "C:\\dir\\text",
            "x:y",
            "a\t.png",
            " \u{202e}abc.jpg",
            "trailing. ",
            "desktop.ini",
            "autorun.inf",
        ] {
            assert!(validate(&[(name.to_owned(), 5)]).is_err(), "{name}");
        }
        assert!(validate(&[("A.txt".into(), 0), ("a.TXT".into(), 1)]).is_err());
        assert!(validate(&[("大文件".into(), u64::MAX)]).is_err());
        assert!(validate(&[]).is_err());
        assert_eq!(validate(&[("设计稿 (2).png".into(), 549), ("空.txt".into(), 0)]).unwrap(), 549);
    }

    fn pair(files: Vec<PathBuf>) -> (Link, Link) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (list, modified) = manifest(&files).unwrap();
        let sender = Link::start(Role::Send(addr, files, list, modified)).unwrap();
        let receiver =
            Link::start(Role::Receive(listener, (Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0)))).unwrap();
        (sender, receiver)
    }
    fn next(link: &Link) -> Event {
        link.rx.recv_timeout(Duration::from_secs(10)).unwrap()
    }
    fn approve(a: &Link, b: &Link) -> String {
        let (Event::Code(code), Event::Code(other)) = (next(a), next(b)) else { panic!("未进入配对") };
        assert_eq!(code, other);
        assert!(code.len() >= 32);
        a.tx.send(Decision::Match).unwrap();
        assert!(b.rx.recv_timeout(Duration::from_millis(100)).is_err());
        b.tx.send(Decision::Match).unwrap();
        code
    }
    #[test]
    fn sender_leaves_pairing_screen_as_soon_as_transfer_starts() {
        let mut panel =
            Panel { code: "TEST CODE".into(), confirmed: true, caption: "等待确认".into(), ..Default::default() };
        panel.progress = 12;
        panel.transfer_started();
        assert!(panel.code.is_empty() && panel.caption.contains("发送") && panel.confirmed);
        let mut recv = Panel { receiving: true, ..Default::default() };
        recv.transfer_started();
        assert!(recv.caption.contains("接收"));
    }
    #[test]
    fn cancel_while_approval_is_pending_is_prompt() {
        let parent = folder();
        let file = parent.join("待确认.txt");
        fs::write(&file, b"data").unwrap();
        let (a, b) = pair(vec![file.clone()]);
        approve(&a, &b);
        assert!(matches!(next(&b), Event::Offer(_)));
        let at = Instant::now();
        drop(a);
        let elapsed = at.elapsed();
        drop(b);
        fs::remove_file(file).unwrap();
        fs::remove_dir(parent).unwrap();
        assert!(elapsed < Duration::from_secs(2), "等待对方确认时取消耗时 {elapsed:?}");
    }
    #[test]
    fn changing_file_during_pairing_is_rejected() {
        let parent = folder();
        let path = parent.join("文件.txt");
        fs::write(&path, b"first").unwrap();
        let (a, b) = pair(vec![path.clone()]);
        let (Event::Code(_), Event::Code(_)) = (next(&a), next(&b)) else { panic!("未进入配对") };
        fs::write(&path, b"second").unwrap();
        a.tx.send(Decision::Match).unwrap();
        b.tx.send(Decision::Match).unwrap();
        let refused = matches!(next(&b), Event::Error(_));
        drop((a, b));
        fs::remove_file(path).unwrap();
        fs::remove_dir(parent).unwrap();
        assert!(refused, "不应提交配对过程中替换的文件");
    }
    #[test]
    fn expires_without_a_peer_or_user_response() {
        let open = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = open.local_addr().unwrap();
        let local = (Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST);
        let begin = Instant::now();
        let err = accept(open, local, &Control::default(), Duration::from_millis(50)).unwrap_err();
        assert!(err.to_string().contains("接收已关闭") && begin.elapsed() < Duration::from_secs(2));
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_err());
        let (_tx, rx) = mpsc::channel();
        let wait = decision(&rx, &Control::default(), Duration::from_millis(60));
        assert!(wait.is_err_and(|e| e.to_string().contains("过期")));
    }
    #[test]
    fn partial_transfer_aborted_leaves_only_original() {
        let parent = folder();
        let file = parent.join("测试原件.bin");
        // 双方配对后只发第一块并关闭写端，不依赖线程调度抢在传输结束前取消。
        fs::write(&file, vec![11u8; BLOCK * 2]).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = listener.local_addr().unwrap();
        let b = Link::start(Role::Receive(listener, (Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST))).unwrap();
        let state = Control::default();
        let (mut pipe, code) = Pipe::pair(TcpStream::connect(endpoint).unwrap(), true, &state).unwrap();
        assert!(matches!(next(&b), Event::Code(other) if other == code));
        b.tx.send(Decision::Match).unwrap();
        pipe.send(b"match").unwrap();
        pipe.require(b"match").unwrap();
        let (list, _) = manifest(std::slice::from_ref(&file)).unwrap();
        pipe.send(&serde_json::to_vec(&list).unwrap()).unwrap();
        assert!(matches!(next(&b), Event::Offer(_)));
        b.tx.send(Decision::Save(parent.clone())).unwrap();
        pipe.require(b"receive").unwrap();
        pipe.send(&[11u8; BLOCK]).unwrap();
        pipe.stream.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(matches!(next(&b), Event::Error(_)));
        assert_eq!(b.state.progress.load(Ordering::Relaxed), BLOCK as u64);
        drop(b);
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
        assert_eq!(fs::metadata(&file).unwrap().len(), 2 * BLOCK as u64);
        fs::remove_file(file).unwrap();
        fs::remove_dir(parent).unwrap();
    }
    #[test]
    fn attachment_check_does_not_accept_replaced_or_missing_file() {
        let parent = folder();
        let file = parent.join("不完整.txt");
        assert!(check_attachment(&file, 3).is_err());
        fs::write(&file, b"hello").unwrap();
        assert!(check_attachment(&file, 3).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"hello");
        fs::remove_file(file).unwrap();
        fs::remove_dir(parent).unwrap();
    }
    fn folder() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "ClothesRack-LAN-{}-{}-{:?}",
            std::process::id(),
            now(),
            thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn requires_both_approvals_and_folder_before_writing() {
        let parent = folder();
        let file = parent.join("原件.txt");
        let empty = parent.join("空.bin");
        let bytes = "合成文本\n".repeat(20757).into_bytes();
        fs::write(&file, &bytes).unwrap();
        fs::write(&empty, []).unwrap();
        let (a, b) = pair(vec![file.clone(), empty.clone()]);
        let old = approve(&a, &b);
        let Event::Offer(list) = next(&b) else { panic!("没有文件清单") };
        assert_eq!(list, vec![("原件.txt".into(), bytes.len() as u64), ("空.bin".into(), 0)]);
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 2);
        b.tx.send(Decision::Save(parent.clone())).unwrap();
        let saved = match next(&b) {
            Event::Done(Some(saved)) => saved,
            Event::Error(msg) => panic!("接收失败 {msg}"),
            _ => panic!("未完成接收"),
        };
        assert!(matches!(next(&a), Event::Sending));
        assert!(matches!(next(&a), Event::Done(None)));
        assert_eq!(saved.parent().unwrap(), parent);
        assert_eq!(fs::read(saved.join("原件.txt")).unwrap(), bytes);
        assert_eq!(fs::read(saved.join("空.bin")).unwrap(), Vec::<u8>::new());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        drop((a, b));
        let (a, b) = pair(vec![file.clone()]);
        assert_ne!(old, approve(&a, &b));
        assert!(matches!(next(&b), Event::Offer(_)));
        drop(b);
        assert!(matches!(next(&a), Event::Error(_)));
        drop(a);
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 3);
        for path in [file, empty, saved.join("原件.txt"), saved.join("空.bin")] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(saved).unwrap();
        fs::remove_dir(parent).unwrap();
    }
    #[test]
    fn refusing_or_closing_stops_listener_and_pending_connection() {
        let open = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = open.local_addr().unwrap();
        let listener = Link::start(Role::Receive(open, (Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST))).unwrap();
        drop(listener);
        assert!(TcpStream::connect_timeout(&endpoint, Duration::from_millis(130)).is_err());
        let parent = folder();
        let file = parent.join("未确认不应读取.txt");
        fs::write(&file, []).unwrap();
        let (a, b) = pair(vec![file.clone()]);
        assert!(matches!(next(&a), Event::Code(_)));
        drop(a);
        assert!(matches!(next(&b), Event::Code(_)));
        b.tx.send(Decision::Match).unwrap();
        assert!(matches!(next(&b), Event::Error(_)));
        fs::remove_file(file).unwrap();
        fs::remove_dir(parent).unwrap();
    }
}
