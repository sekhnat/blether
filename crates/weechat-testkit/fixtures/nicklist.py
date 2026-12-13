# Test fixture: build a nicklist on buffer core.<arg> and expose commands to mutate it.
import weechat

weechat.register("tk_nicklist", "testkit", "1", "MIT", "testkit nicklist fixture", "", "")


def _buf(name):
    return weechat.buffer_search("core", name)


def cmd_cb(data, buffer, args):
    # /tk_nick <buffer> add|prefix|remove|group|ungroup <nick-or-group> [value]
    argv = args.split()
    if len(argv) < 3:
        return weechat.WEECHAT_RC_ERROR
    b = _buf(argv[0])
    action, name = argv[1], argv[2]
    value = argv[3] if len(argv) > 3 else ""
    weechat.buffer_set(b, "nicklist", "1")
    if action == "group":
        weechat.nicklist_add_group(b, "", name, "weechat.color.nicklist_group", 1)
    elif action == "add":
        g = weechat.nicklist_search_group(b, "", value) if value else ""
        weechat.nicklist_add_nick(b, g, name, "lightgreen", "@" if value == "000|o" else "", "lightgreen", 1)
    elif action == "prefix":
        n = weechat.nicklist_search_nick(b, "", name)
        weechat.nicklist_nick_set(b, n, "prefix", value)
    elif action == "ungroup":
        weechat.nicklist_remove_group(b, weechat.nicklist_search_group(b, "", name))
    elif action == "remove":
        n = weechat.nicklist_search_nick(b, "", name)
        weechat.nicklist_remove_nick(b, n)
    return weechat.WEECHAT_RC_OK


weechat.hook_command("tk_nick", "testkit nicklist control", "", "", "", "cmd_cb", "")
