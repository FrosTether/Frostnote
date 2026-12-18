//! JNI entry points for `tech.finux.qoin.QoinNative` (android/core).
//! Errors are thrown as IllegalStateException with the Rust message.
use crate::{Events, R};
use jni::{
    objects::{JClass, JObject, JString, JValue},
    sys::{jint, jlong, jstring},
    JNIEnv,
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::null_mut,
};

fn text(env: &mut JNIEnv, j: &JString) -> R<String> {
    env.get_string(j).map(Into::into).map_err(|e| e.to_string())
}
fn port(p: jint) -> R<u16> {
    u16::try_from(p).map_err(|_| "bad port".to_string())
}
fn finish(env: &mut JNIEnv, r: std::thread::Result<R<String>>) -> jstring {
    let msg = match r {
        Ok(Ok(v)) => return env.new_string(v).map_or(null_mut(), |j| j.into_raw()),
        Ok(Err(e)) => e,
        Err(_) => "internal error".into(),
    };
    let _ = env.throw_new("java/lang/IllegalStateException", msg);
    null_mut()
}
macro_rules! export {
    ($name:ident ($env:ident $(, $a:ident : $t:ty)*) $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name<'l>(mut $env: JNIEnv<'l>, _: JClass<'l> $(, $a: $t)*) -> jstring {
            let r = catch_unwind(AssertUnwindSafe(|| -> R<String> { $body }));
            finish(&mut $env, r)
        }
    };
}

export!(Java_tech_finux_qoin_QoinNative_request(env, host: JString<'l>, p: jint, cmd: JString<'l>) {
    let (h, c) = (text(&mut env, &host)?, text(&mut env, &cmd)?);
    crate::request(&h, port(p)?, &c)
});
export!(Java_tech_finux_qoin_QoinNative_walletCreate(env, path: JString<'l>, pass: JString<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    crate::wallet_create(&text(&mut env, &path)?, &p)
});
export!(Java_tech_finux_qoin_QoinNative_walletAddress(env, path: JString<'l>, pass: JString<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    crate::wallet_address(&text(&mut env, &path)?, &p)
});
export!(Java_tech_finux_qoin_QoinNative_walletImport(env, src: JString<'l>, dst: JString<'l>, pass: JString<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    crate::wallet_import(&text(&mut env, &src)?, &text(&mut env, &dst)?, &p)
});
export!(Java_tech_finux_qoin_QoinNative_bundleRestore(env, src: JString<'l>, dst: JString<'l>, pass: JString<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    crate::bundle_restore(&text(&mut env, &src)?, &text(&mut env, &dst)?, &p)
});
export!(Java_tech_finux_qoin_QoinNative_bundleBackup(env, host: JString<'l>, pt: jint, wallet: JString<'l>, dst: JString<'l>, pass: JString<'l>, name: JString<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    crate::bundle_backup(
        &text(&mut env, &host)?, port(pt)?, &text(&mut env, &wallet)?,
        &text(&mut env, &dst)?, &p, &text(&mut env, &name)?,
    )
});
export!(Java_tech_finux_qoin_QoinNative_stop(env) {
    let _ = &mut env;
    crate::stop();
    Ok(String::new())
});

/// Calls back into a `tech.finux.qoin.WeaveListener`.
struct Listener<'a, 'l> {
    env: &'a mut JNIEnv<'l>,
    obj: &'a JObject<'l>,
}
impl<'l> Listener<'_, 'l> {
    fn call(&mut self, name: &str, sig: &str, args: &[JValue]) -> R<()> {
        let r = self.env.call_method(self.obj, name, sig, args);
        if self.env.exception_check().unwrap_or(false) {
            let _ = self.env.exception_clear();
            return Err(format!("{name} callback threw"));
        }
        r.map(|_| ()).map_err(|e| e.to_string())
    }
    fn string(&mut self, s: &str) -> R<JString<'l>> {
        self.env.new_string(s).map_err(|e| e.to_string())
    }
}
impl Events for Listener<'_, '_> {
    fn tick(&mut self, part_b: bool, sec: u32, solved: bool, hashes: u64, shares: u64) -> R<()> {
        self.call(
            "onTick",
            "(ZIZJJ)V",
            &[
                JValue::Bool(part_b.into()),
                JValue::Int(sec as jint),
                JValue::Bool(solved.into()),
                JValue::Long(hashes as jlong),
                JValue::Long(shares as jlong),
            ],
        )
    }
    fn log(&mut self, msg: &str) -> R<()> {
        let m = self.string(msg)?;
        let r = self.call("onLog", "(Ljava/lang/String;)V", &[JValue::Object(&*m)]);
        let _ = self.env.delete_local_ref(m);
        r
    }
    fn round(&mut self, height: u64, won: bool, msg: &str) -> R<()> {
        let m = self.string(msg)?;
        let r = self.call(
            "onRound",
            "(JZLjava/lang/String;)V",
            &[JValue::Long(height as jlong), JValue::Bool(won.into()), JValue::Object(&*m)],
        );
        let _ = self.env.delete_local_ref(m);
        r
    }
}

export!(Java_tech_finux_qoin_QoinNative_weave(env, host: JString<'l>, pt: jint, wallet: JString<'l>, pass: JString<'l>, rest: jlong, listener: JObject<'l>) {
    let p = zeroize::Zeroizing::new(text(&mut env, &pass)?);
    let (h, w) = (text(&mut env, &host)?, text(&mut env, &wallet)?);
    let mut l = Listener { env: &mut env, obj: &listener };
    crate::weave(&h, port(pt)?, &w, &p, rest.max(0) as u64, &mut l)
});
