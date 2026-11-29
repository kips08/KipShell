//! Built-in panel brightness through WMI (`root\wmi`), as the mod and Windows' own slider do.

use windows::core::{w, BSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE,
};

/// Per-call wait for WMI, so a stuck provider can't hold the system thread for long.
const TIMEOUT_MS: i32 = 2000;

pub struct Brightness {
    wmi: IWbemServices,
}

fn first(e: &IEnumWbemClassObject) -> Option<IWbemClassObject> {
    let mut objs = [None];
    let mut n = 0u32;
    // SAFETY: fetches one object into a local slot.
    let _ = unsafe { e.Next(TIMEOUT_MS, &mut objs, &mut n) };
    objs[0].take().filter(|_| n == 1)
}

impl Brightness {
    pub fn new() -> Option<Brightness> {
        // SAFETY: connects to the local WMI namespace on this COM thread and sets the usual
        // proxy security so calls are allowed.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let wmi = locator
                .ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
                .ok()?;
            CoSetProxyBlanket(&wmi, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
                .ok()?;
            Some(Brightness { wmi })
        }
    }

    fn query(&self, wql: &str) -> Option<IWbemClassObject> {
        let flags = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
        // SAFETY: a WQL query on our service; the enumerator is released when dropped.
        let e = unsafe { self.wmi.ExecQuery(&BSTR::from("WQL"), &BSTR::from(wql), flags, None) }.ok()?;
        first(&e)
    }

    /// Current level 0..100 of the active built-in panel; None without one (desktop monitors).
    pub fn read(&self) -> Option<u8> {
        let obj = self.query("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
        let mut v = VARIANT::default();
        // SAFETY: reads one property into a VARIANT we own.
        unsafe { obj.Get(w!("CurrentBrightness"), 0, &mut v, None, None) }.ok()?;
        u32::try_from(&v).ok().map(|b| b.min(100) as u8)
    }

    pub fn set(&self, level: u8) -> Option<()> {
        let target = self.query("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")?;
        let mut path = VARIANT::default();
        // SAFETY: WMI calls on objects we hold; every out-pointer is a local we own.
        unsafe {
            target.Get(w!("__PATH"), 0, &mut path, None, None).ok()?;
            let path = BSTR::try_from(&path).ok()?;
            let mut class = None;
            self.wmi.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None).ok()?;
            let mut input = None;
            class?.GetMethod(w!("WmiSetBrightness"), 0, &mut input, std::ptr::null_mut()).ok()?;
            let args = input?.SpawnInstance(0).ok()?;
            // WMI takes a CIM uint32 as VT_I4 only; VT_UI4 is a type mismatch.
            args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
            args.Put(w!("Brightness"), 0, &VARIANT::from(level.min(100)), 0).ok()?;
            self.wmi
                .ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &args, None, None)
                .ok()?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes the real panel's brightness and puts it back. Run by hand on a laptop:
    /// cargo test -p island-win brightness -- --ignored
    #[test]
    #[ignore]
    fn set_changes_the_panel_level() {
        // SAFETY: COM for this test thread.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let b = Brightness::new().expect("wmi");
        let was = b.read().expect("a built-in panel");
        let want = if was > 50 { was - 20 } else { was + 20 };
        let set = b.set(want);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let now = b.read();
        b.set(was);
        assert_eq!((set, now), (Some(()), Some(want)));
    }
}
