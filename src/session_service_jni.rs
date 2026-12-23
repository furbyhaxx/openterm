use crate::session_service::{ServiceSummary, registry};
use jni::errors::LogErrorAndDefault;
use jni::objects::{Global, JClass};
use jni::{Env, EnvUnowned, JValue, JavaVM, jni_sig, jni_str};
use std::sync::{Mutex, OnceLock};

static BRIDGE: OnceLock<Global<JClass<'static>>> = OnceLock::new();
static LAST: Mutex<Option<ServiceSummary>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_rune_app_1openterm_SessionBridge_nativeAttach<'local>(
    mut unowned: EnvUnowned<'local>,
    class: JClass<'local>,
) {
    unowned
        .with_env(|env| -> jni::errors::Result<()> {
            let _ = BRIDGE.set(env.new_global_ref(class)?);
            Ok(())
        })
        .resolve::<LogErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_rune_app_1openterm_SessionBridge_nativeDisconnectAll<'local>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    unowned
        .with_env(|_| -> jni::errors::Result<()> {
            registry::disconnect_all();
            Ok(())
        })
        .resolve::<LogErrorAndDefault>();
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

pub(crate) fn sync(summary: &ServiceSummary) {
    let Some(class) = BRIDGE.get() else { return };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref() == Some(summary) {
        return;
    }
    let mut details = Vec::new();
    let hosts: Vec<_> = summary.sessions.iter().chain(&summary.connecting).map(String::as_str).collect();
    if !hosts.is_empty() {
        details.push(hosts.join(", "));
    }
    if summary.forwards > 0 {
        details.push(count(summary.forwards, "forward"));
    }
    if summary.transfers > 0 {
        details.push(count(summary.transfers, "transfer"));
    }
    let title = if !summary.sessions.is_empty() {
        format!("{} connected", count(summary.sessions.len(), "session"))
    } else if !summary.connecting.is_empty() {
        "Connecting".into()
    } else if !details.is_empty() {
        "OpenTerm active".into()
    } else {
        String::new()
    };
    let result = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread_for_scope(|env: &mut Env<'_>| -> jni::errors::Result<()> {
            let title = env.new_string(title)?;
            let detail = env.new_string(details.join(" · "))?;
            env.call_static_method(
                class,
                jni_str!("sync"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&title), JValue::Object(&detail)],
            )?;
            Ok(())
        })
    });
    match result {
        Ok(()) => *last = Some(summary.clone()),
        Err(error) => eprintln!("Could not update SSH service: {error}"),
    }
}
