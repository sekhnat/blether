# Test fixture: print lines with arbitrary prefix/tags (the /print command cannot set a
# prefix separated by a real tab from relay input).
import weechat

weechat.register("tk_lines", "testkit", "1", "MIT", "testkit line printer", "", "")


def cmd_cb(data, buffer, args):
    # /tk_print <buffer-full-name> <tags|-> <prefix|-> <message...>
    argv = args.split(" ", 3)
    if len(argv) < 4:
        return weechat.WEECHAT_RC_ERROR
    plugin, _, name = argv[0].partition(".")
    b = weechat.buffer_search(plugin, name)
    tags = "" if argv[1] == "-" else argv[1]
    prefix = "" if argv[2] == "-" else argv[2]
    msg = argv[3].replace("\\x02", "\x02").replace("\\x03", "\x03")
    weechat.prnt_date_tags(b, 0, tags, prefix + "\t" + msg)
    return weechat.WEECHAT_RC_OK


weechat.hook_command("tk_print", "testkit print", "", "", "", "cmd_cb", "")
