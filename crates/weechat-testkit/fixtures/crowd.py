# Test fixture: a buffer with many lines and many members, for the UI at scale.
import weechat

weechat.register("tk_crowd", "testkit", "1", "MIT", "testkit crowd", "", "")


def cmd_cb(data, buffer, args):
    # /tk_crowd <name> <lines> <members>
    argv = args.split()
    if len(argv) != 3:
        return weechat.WEECHAT_RC_ERROR
    name, lines, members = argv[0], int(argv[1]), int(argv[2])
    b = weechat.buffer_new(name, "", "", "", "")
    weechat.buffer_set(b, "nicklist", "1")
    weechat.buffer_set(b, "title", "A crowd")
    ops = weechat.nicklist_add_group(b, "", "000|o", "weechat.color.nicklist_group", 1)
    rest = weechat.nicklist_add_group(b, "", "999|...", "weechat.color.nicklist_group", 1)
    for i in range(members):
        group, prefix = (ops, "@") if i < 20 else (rest, " ")
        weechat.nicklist_add_nick(b, group, "member%04d" % i, "default", prefix, "lightgreen", 1)
    for i in range(lines):
        weechat.prnt_date_tags(b, 0, "irc_privmsg,nick_member%04d,log1" % (i % members), "member%04d\tline %d of the crowd" % (i % members, i))
    return weechat.WEECHAT_RC_OK


weechat.hook_command("tk_crowd", "testkit crowd", "", "", "", "cmd_cb", "")
