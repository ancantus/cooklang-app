//! Binary crate: the Android entry point of the app.
//!
//! Deliberately thin — it initializes platform services and launches the
//! Dioxus UI ([`ui::App`]). All logic that can be tested on the host lives
//! in the library crate (`cooklang_client`), so the unit tests there run
//! without the GUI dependency tree (see Cargo.toml features).
mod ui;

/// Entry point: initialize the TLS platform verifier on Android, then
/// launch the Dioxus app ([`ui::App`]).
fn main() {
    #[cfg(target_os = "android")]
    init_rustls_platform_verifier();
    dioxus::launch(ui::App);
}

/// Initialize rustls' Android platform verifier.
///
/// The gix HTTP transport uses reqwest with rustls, whose default certificate
/// verifier on Android looks up the system trust store through JNI. That
/// lookup panics unless the verifier is initialized with the app context
/// before the first HTTPS request, so do it once at startup.
#[cfg(target_os = "android")]
fn init_rustls_platform_verifier() {
    use jni::{JavaVM, objects::JObject};

    let android = ndk_context::android_context();

    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) };

    let result: Result<(), jni::errors::Error> = vm.attach_current_thread(|env| {
        // The context pointer from the Android glue outlives this scope; the
        // verifier stores its own global reference before returning.
        let context =
            unsafe { JObject::from_raw(env, android.context().cast::<jni::sys::_jobject>()) };
        rustls_platform_verifier::android::init_with_env(env, context)?;
        Ok(())
    });

    if let Err(error) = result {
        eprintln!("TLS platform verifier initialization failed: {error}");
    }
}
