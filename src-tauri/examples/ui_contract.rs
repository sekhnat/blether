//! The JSON schema of every type Blether sends to the page (events and command results), as
//! serialized. `ui/scripts/gen-types.mjs` turns it into `ui/src/lib/generated.ts`:
//!
//!   cargo run -q -p blether --example ui_contract | node ui/scripts/gen-types.mjs
//!
//! CI runs both and fails when the file checked in differs.

use blether_lib::admin::{
    Alias, ChannelInfo, ChannelList, Filters, Ignore, ListEntry, Network, OptionHelp, OptionValue, Plugins, Proxies, Relay, RepoScript, Scripts,
    SecuredData, SignInResult, Triggers,
};
use blether_lib::core::{ConnectionInfo, Mention, PageEvent, SearchResults, UiEvent};
use blether_lib::settings::Settings;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};
use weechat_api::Completion;

fn main() {
    let mut generator = SchemaSettings::draft07().for_serialize().into_generator();
    // The roots: each named type they reach becomes a definition of its own.
    let roots = [
        ("UiEvent", generator.subschema_for::<UiEvent>()),
        ("PageEvent", generator.subschema_for::<PageEvent>()),
        ("Settings", generator.subschema_for::<Settings>()),
        ("SearchResults", generator.subschema_for::<SearchResults>()),
        ("ConnectionInfo", generator.subschema_for::<ConnectionInfo>()),
        ("Mention", generator.subschema_for::<Mention>()),
        ("Completion", generator.subschema_for::<Completion>()),
        ("OptionValue", generator.subschema_for::<OptionValue>()),
        ("OptionHelp", generator.subschema_for::<OptionHelp>()),
        ("Network", generator.subschema_for::<Network>()),
        ("ChannelList", generator.subschema_for::<ChannelList>()),
        ("Scripts", generator.subschema_for::<Scripts>()),
        ("RepoScript", generator.subschema_for::<RepoScript>()),
        ("Filters", generator.subschema_for::<Filters>()),
        ("Ignore", generator.subschema_for::<Ignore>()),
        ("ChannelInfo", generator.subschema_for::<ChannelInfo>()),
        ("ListEntry", generator.subschema_for::<ListEntry>()),
        ("Alias", generator.subschema_for::<Alias>()),
        ("Triggers", generator.subschema_for::<Triggers>()),
        ("Plugins", generator.subschema_for::<Plugins>()),
        ("SecuredData", generator.subschema_for::<SecuredData>()),
        ("Relay", generator.subschema_for::<Relay>()),
        ("Proxies", generator.subschema_for::<Proxies>()),
        ("SignInResult", generator.subschema_for::<SignInResult>()),
    ];
    let definitions: Map<String, Value> = generator.take_definitions(true).into_iter().collect();
    let properties: Map<String, Value> = roots.into_iter().map(|(name, schema)| (name.to_owned(), schema.to_value())).collect();
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "title": "Contract",
        "type": "object",
        "properties": properties,
        "definitions": definitions,
    });
    println!("{}", serde_json::to_string_pretty(&schema).expect("a schema serializes"));
}
