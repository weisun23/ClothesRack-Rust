//! 仅通过系统登录项管理本应用，等待用户在系统设置中批准。
use std::io;
/// 在登录项启动时保持菜单栏常驻，手动启动则照常显示首页。
pub fn background() -> bool {
    unsafe { cr_login_launch() }
}
extern "C" {
    fn cr_login_launch() -> bool;
    fn cr_login(change: i32) -> i32;
}
pub fn disabled() -> bool {
    unsafe { cr_login(-1) == 2 }
}
pub fn startup(change: Option<bool>) -> io::Result<bool> {
    if change == Some(true)
        && crate::records::portable(&std::env::current_exe()?, std::env::args_os().any(|x| x == "--portable"))
    {
        return Err(io::Error::other("便携实例不接管登录启动"));
    }
    match unsafe { cr_login(change.map_or(-1, i32::from)) } {
        0 => Ok(false),
        1 | 2 => Ok(true),
        _ => Err(io::Error::other("请将晾衣架放入应用程序文件夹后再设置登录项")),
    }
}
