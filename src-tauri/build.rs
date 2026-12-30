fn main() {
    // Career Agent's Google client is read at compile time (see docs/google-oauth.md); rebuild when it changes.
    for k in ["CA_GOOGLE_CLIENT_ID", "CA_GOOGLE_CLIENT_SECRET", "CA_GOOGLE_VERIFIED"] {
        println!("cargo:rerun-if-env-changed={k}");
    }
    tauri_build::build()
}
