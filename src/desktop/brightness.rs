use windows::{
    core::{w, BSTR, PCWSTR},
    Win32::System::{
        Com::{
            CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        },
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::{
            VariantClear, VariantToUInt32, VariantToUInt32Array, VARIANT, VT_BSTR, VT_I4, VT_UI1,
        },
        Wmi::{
            IEnumWbemClassObject, IWbemClassObject, IWbemContext, IWbemLocator, IWbemServices,
            WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
            WBEM_GENERIC_FLAG_TYPE,
        },
    },
};

struct Apartment;

impl Apartment {
    fn enter() -> Option<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ok()?;
        Some(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

struct Value(VARIANT);

impl Value {
    fn get(object: &IWbemClassObject, name: PCWSTR) -> Option<Self> {
        let mut value = Self(VARIANT::default());
        unsafe { object.Get(name, 0, &mut value.0, None, None) }.ok()?;
        Some(value)
    }

    fn string(&self) -> Option<BSTR> {
        unsafe {
            let data = &*self.0.Anonymous.Anonymous;
            (data.vt == VT_BSTR).then(|| (*data.Anonymous.bstrVal).clone())
        }
    }

    fn number(&self) -> Option<u32> {
        unsafe { VariantToUInt32(&self.0) }.ok()
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        let _ = unsafe { VariantClear(&mut self.0) };
    }
}

fn service() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let none = BSTR::new();
        let service = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &none,
                &none,
                &none,
                0x80,
                &none,
                None::<&IWbemContext>,
            )
            .ok()?;
        CoSetProxyBlanket(
            &service,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(service)
    }
}

fn query(service: &IWbemServices, sql: &str) -> Option<IEnumWbemClassObject> {
    unsafe {
        service.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(sql),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None::<&IWbemContext>,
        )
    }
    .ok()
}

fn next(values: &IEnumWbemClassObject) -> Option<IWbemClassObject> {
    let mut output = [None];
    let mut read = 0;
    unsafe { values.Next(2500, &mut output, &mut read) }
        .ok()
        .ok()?;
    output[0].take()
}

fn target(monitor: &IWbemClassObject, current: u32, step: i32) -> u8 {
    let ideal = (current as i32 + step).clamp(0, 100) as u32;
    if let Some(levels) = Value::get(monitor, w!("Level")) {
        let mut list = [0u32; 256];
        let mut count = 0;
        if unsafe { VariantToUInt32Array(&levels.0, &mut list, &mut count) }.is_ok() {
            let options = &list[..(count as usize).min(list.len())];
            if let Some(&best) = options
                .iter()
                .filter(|&&x| x <= 100 && if step > 0 { x > current } else { x < current })
                .min_by_key(|&&x| x.abs_diff(ideal))
            {
                return best as u8;
            }
            if !options.is_empty() {
                return current.min(100) as u8;
            }
        }
    }
    ideal as u8
}

fn update(service: &IWbemServices, instance: &BSTR, brightness: u8) -> Option<()> {
    let mut method_class = None;
    unsafe {
        service.GetObject(
            &BSTR::from("WmiMonitorBrightnessMethods"),
            WBEM_GENERIC_FLAG_TYPE(0),
            None::<&IWbemContext>,
            Some(&mut method_class),
            None,
        )
    }
    .ok()?;
    let method_class = method_class?;
    let name = w!("WmiSetBrightness");
    let mut signature = None;
    let mut returned = None;
    unsafe { method_class.GetMethod(name, 0, &mut signature, &mut returned) }.ok()?;
    let request = unsafe { signature?.SpawnInstance(0) }.ok()?;
    let mut timeout = Value(VARIANT::default());
    let mut amount = Value(VARIANT::default());
    unsafe {
        let value = &mut *timeout.0.Anonymous.Anonymous;
        value.vt = VT_I4;
        value.Anonymous.lVal = 0;
        let value = &mut *amount.0.Anonymous.Anonymous;
        value.vt = VT_UI1;
        value.Anonymous.bVal = brightness;
        request.Put(w!("Timeout"), 0, &timeout.0, 0).ok()?;
        request.Put(w!("Brightness"), 0, &amount.0, 0).ok()?;
        let mut output = None;
        service
            .ExecMethod(
                instance,
                &BSTR::from("WmiSetBrightness"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None::<&IWbemContext>,
                &request,
                Some(&mut output),
                None,
            )
            .ok()?;
        let answer = Value::get(&output?, w!("ReturnValue"))?.number()?;
        (answer == 0).then_some(())
    }
}

pub fn adjust(step: i32) -> Option<()> {
    let _apartment = Apartment::enter()?;
    let service = service()?;
    let monitors = query(
        &service,
        "SELECT * FROM WmiMonitorBrightness WHERE Active=True",
    )?;
    while let Some(display) = next(&monitors) {
        let Some(name) = Value::get(&display, w!("InstanceName")).and_then(|item| item.string())
        else {
            continue;
        };
        let Some(current) =
            Value::get(&display, w!("CurrentBrightness")).and_then(|item| item.number())
        else {
            continue;
        };
        let brightness = target(&display, current, step);
        if u32::from(brightness) == current {
            return Some(());
        }
        let methods = query(&service, "SELECT * FROM WmiMonitorBrightnessMethods")?;
        while let Some(method) = next(&methods) {
            if Value::get(&method, w!("InstanceName"))
                .and_then(|item| item.string())
                .as_ref()
                != Some(&name)
            {
                continue;
            }
            let Some(path) = Value::get(&method, w!("__PATH")).and_then(|item| item.string())
            else {
                continue;
            };
            if update(&service, &path, brightness).is_some() {
                return Some(());
            }
        }
    }
    None
}
