"""Makes the copy of `if-addrs` that the phone engine is built with.

Since Android 11 a program may not ask the system for its network interfaces
that way. The app can, and writes them to a file: one line for each address,
"name index address prefix". This copy reads that file. Nothing else changes,
and the desktop app uses the original.
"""
import shutil
import sys
from pathlib import Path

version, target = sys.argv[1], Path(sys.argv[2])
source = next((Path.home() / ".cargo/registry/src").glob(f"*/if-addrs-{version}"))
shutil.rmtree(target, ignore_errors=True)
shutil.copytree(source, target)
path = target / "src/lib.rs"
code = path.read_text()
old = """#[cfg(not(windows))]
pub fn get_if_addrs() -> io::Result<Vec<Interface>> {
    getifaddrs_posix::get_if_addrs()
}"""
if code.count(old) != 1:
    sys.exit("if-addrs changed; look at it before going on")
new = """#[cfg(not(windows))]
pub fn get_if_addrs() -> io::Result<Vec<Interface>> {
    let Some(file) = std::env::var_os("TEKADROP_INTERFACES") else {
        return getifaddrs_posix::get_if_addrs();
    };
    let mut found = Vec::new();
    for line in std::fs::read_to_string(file)?.lines() {
        let mut words = line.split(' ');
        let (Some(name), Some(index), Some(ip), Some(prefix)) = (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        let (Ok(index), Ok(ip), Ok(prefixlen)) = (index.parse(), ip.parse::<Ipv4Addr>(), prefix.parse::<u8>()) else {
            continue;
        };
        let bits = u32::MAX.checked_shl(32 - u32::from(prefixlen.min(32))).unwrap_or(0);
        let host = u32::from(ip);
        found.push(Interface {
            name: name.to_string(),
            addr: IfAddr::V4(Ifv4Addr {
                ip,
                netmask: bits.into(),
                prefixlen,
                broadcast: Some((host | !bits).into()),
            }),
            index: Some(index),
            oper_status: IfOperStatus::Up,
            is_p2p: false,
        });
    }
    Ok(found)
}"""
path.write_text(code.replace(old, new))
