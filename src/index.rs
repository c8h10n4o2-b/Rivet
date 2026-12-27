// SPDX-License-Identifier: MPL-2.0
//! Read the local Windows Search catalog through the built-in ADO provider.
use crate::model::wide;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::System::{Com::*, Variant::VARIANT},
    core::*,
};

fn invoke(
    obj: &IDispatch,
    name: &str,
    flags: DISPATCH_FLAGS,
    mut args: Vec<VARIANT>,
) -> Result<VARIANT> {
    let mut id = 0;
    let mut result = VARIANT::default();
    let guid = GUID::zeroed();
    let name = wide(name);
    args.reverse();
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as _,
        ..Default::default()
    };
    unsafe {
        obj.GetIDsOfNames(&guid, &PCWSTR(name.as_ptr()), 1, 0x400, &mut id)?;
        obj.Invoke(
            id,
            &guid,
            0x400,
            flags,
            &params,
            Some(&mut result),
            None,
            None,
        )?;
    }
    Ok(result)
}
fn sql(s: &str) -> String {
    s.replace('\'', "''")
}
pub fn lookup(
    root: &Path,
    term: &str,
    content: bool,
    stop: &AtomicBool,
    mut emit: impl FnMut(PathBuf),
) -> Result<()> {
    let scope = root.to_str().ok_or_else(Error::empty)?;
    if scope.starts_with(r"\\") || term.is_empty() {
        return Err(Error::empty());
    }
    let filter = if content {
        format!("FREETEXT(System.Search.Contents, '{}')", sql(term))
    } else {
        format!(
            "System.FileName LIKE '%{}%'",
            sql(term).replace('*', "%").replace('?', "_")
        )
    };
    let query = format!(
        "SELECT {} System.ItemPathDisplay FROM SYSTEMINDEX WHERE SCOPE='file:{}' AND {}",
        if content { "" } else { "TOP 256" },
        sql(scope),
        filter
    );
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let result = (|| {
        let conn: IDispatch = unsafe {
            CoCreateInstance(
                &CLSIDFromProgID(w!("ADODB.Connection"))?,
                None,
                CLSCTX_INPROC_SERVER,
            )?
        };
        invoke(
            &conn,
            "Open",
            DISPATCH_METHOD,
            vec!["Provider=Search.CollatorDSO;Extended Properties='Application=Windows';".into()],
        )?;
        let rs = IDispatch::try_from(&invoke(
            &conn,
            "Execute",
            DISPATCH_METHOD,
            vec![query.as_str().into()],
        )?)?;
        let fields = IDispatch::try_from(&invoke(&rs, "Fields", DISPATCH_PROPERTYGET, vec![])?)?;
        let field = IDispatch::try_from(&invoke(
            &fields,
            "Item",
            DISPATCH_PROPERTYGET,
            vec![0i32.into()],
        )?)?;
        while !stop.load(Ordering::Relaxed)
            && !bool::try_from(&invoke(&rs, "EOF", DISPATCH_PROPERTYGET, vec![])?)?
        {
            let value = BSTR::try_from(&invoke(&field, "Value", DISPATCH_PROPERTYGET, vec![])?)?;
            let p = PathBuf::from(std::ffi::OsString::from_wide(&value));
            if p.starts_with(root) && p != root {
                emit(p)
            }
            invoke(&rs, "MoveNext", DISPATCH_METHOD, vec![])?;
        }
        Ok(())
    })();
    unsafe { CoUninitialize() };
    result
}
use std::os::windows::ffi::OsStringExt;
