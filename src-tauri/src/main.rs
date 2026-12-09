// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Started by ssh as SSH_ASKPASS: pass the prompt to the running app, nothing else.
    if weechat_local::ssh::askpass::is_helper() {
        weechat_local::ssh::askpass::helper_main();
    }
    blether_lib::run()
}
