// 手机版界面文字：中文 / English / 日本語（第 100 项）。服务器和 Rust 层的提示由 Rust 那边翻好再给过来。
import 'dart:ui';

enum Lang { zh, en, ja }

Lang systemLang() {
  final code = PlatformDispatcher.instance.locale.languageCode;
  if (code == 'zh') return Lang.zh;
  if (code == 'ja') return Lang.ja;
  return Lang.en;
}

Lang lang = systemLang();

String langCode(Lang l) => switch (l) { Lang.zh => 'zh', Lang.en => 'en', Lang.ja => 'ja' };

const Map<String, List<String>> _t = {
  'tagline': ['和朋友开黑用的加密语音', 'Encrypted voice chat for gaming with friends', '友だちとゲームするための暗号化ボイスチャット'],
  'server': ['服务器地址', 'Server address', 'サーバーアドレス'],
  'server_hint': ['地址:端口，或粘贴邀请码', 'host:port, or paste an invite', 'ホスト:ポート、または招待コードを貼り付け'],
  'name': ['昵称', 'Nickname', 'ニックネーム'],
  'code': ['授权码', 'Access code', 'アクセスコード'],
  'code_saved': ['已保存，留空就用上次的', 'Saved. Leave empty to reuse it', '保存済み。空欄なら前回のものを使います'],
  'sign_in': ['登录', 'Sign in', 'ログイン'],
  'connecting': ['正在连接…', 'Connecting…', '接続中…'],
  'reconnecting': ['连接断了，正在重连…', 'Connection lost. Reconnecting…', '接続が切れました。再接続中…'],
  'paste_invite': ['粘贴邀请码', 'Paste invite', '招待コードを貼り付け'],
  'invite_filled': ['已从邀请码填好服务器地址和授权码', 'Server address and code filled from the invite', '招待コードからサーバーとコードを入力しました'],
  'already_online_title': ['这个授权码正在别处在线', 'This code is signed in elsewhere', 'このコードは別の場所でログイン中です'],
  'already_online_body': ['在「{dev}」上在线。要把它顶下线、在这台手机上登录吗？', 'It is online on “{dev}”. Sign that device out and sign in here?', '「{dev}」でログイン中です。そちらをログアウトさせて、このスマホでログインしますか？'],
  'take_over': ['在这里登录', 'Sign in here', 'ここでログイン'],
  'cancel': ['取消', 'Cancel', 'キャンセル'],
  'channels': ['频道', 'Channels', 'チャンネル'],
  'messages': ['消息', 'Messages', 'メッセージ'],
  'settings': ['设置', 'Settings', '設定'],
  'tap_to_join': ['点频道加入语音', 'Tap a channel to join voice', 'チャンネルをタップして参加'],
  'join': ['加入', 'Join', '参加'],
  'leave': ['离开', 'Leave', '退出'],
  'mute': ['闭麦', 'Mute', 'ミュート'],
  'unmute': ['开麦', 'Unmute', 'ミュート解除'],
  'deafen': ['静音', 'Deafen', 'スピーカーミュート'],
  'undeafen': ['取消静音', 'Undeafen', 'スピーカーミュート解除'],
  'hold_to_talk': ['按住说话', 'Hold to talk', '押して話す'],
  'in_voice': ['语音中', 'In voice', '通話中'],
  'mic_denied': ['没有麦克风权限，进不了语音。请在系统设置里允许 VOC 使用麦克风。', 'Microphone access is off, so you can’t join voice. Allow VOC to use the microphone in system settings.', 'マイクの権限がないため参加できません。システム設定で VOC にマイクを許可してください。'],
  'channel_chat': ['频道聊天', 'Channel chat', 'チャンネルチャット'],
  'chat_need_channel': ['进一个频道后，就能和频道里的人聊天', 'Join a channel to chat with the people in it', 'チャンネルに参加すると、その中の人とチャットできます'],
  'dms': ['私聊', 'Direct messages', 'ダイレクトメッセージ'],
  'no_dms': ['点成员名字就能私聊', 'Tap a member’s name to message them', 'メンバー名をタップしてメッセージ'],
  'message_hint': ['发消息（端到端加密）', 'Message (end-to-end encrypted)', 'メッセージ（エンドツーエンド暗号化）'],
  'send': ['发送', 'Send', '送信'],
  'edited': ['（已编辑）', '(edited)', '（編集済み）'],
  'message_to': ['私聊', 'Message', 'メッセージ'],
  'push_to_talk': ['按键说话', 'Push to talk', 'プッシュトゥトーク'],
  'push_to_talk_desc': ['开着时只有按住按钮才发声；关着时说话自动发送', 'When on, you only transmit while holding the button. When off, your voice is sent automatically', 'オンにするとボタンを押している間だけ送信します。オフなら話すと自動で送信します'],
  'speaker': ['外放', 'Speaker', 'スピーカー'],
  'speaker_desc': ['关掉就用听筒', 'Turn off to use the earpiece', 'オフで受話口を使います'],
  'language': ['语言', 'Language', '言語'],
  'sign_out': ['退出登录', 'Sign out', 'ログアウト'],
  'forget_code': ['忘掉保存的授权码', 'Forget saved access code', '保存したコードを削除'],
  'members': ['{n} 人', '{n} people', '{n} 人'],
  'me': ['（我）', '(you)', '（自分）'],
  'music': ['在放 {x}', 'Playing {x}', '{x} を再生中'],
  'sharing': ['在共享屏幕', 'Sharing screen', '画面共有中'],
  'empty_server': ['服务器上还没有频道', 'No channels on this server yet', 'このサーバーにはまだチャンネルがありません'],
  'watch': ['观看', 'Watch', '見る'],
  'watching_x': ['正在看 {x}', 'Watching {x}', '{x} を視聴中'],
  'watch_failed': ['打不开画面', 'Couldn’t open the video', '映像を開けませんでした'],
  'waiting_video': ['等画面…', 'Waiting for video…', '映像を待っています…'],
  'camera_on': ['开着摄像头', 'Camera on', 'カメラオン'],
  'share_screen': ['共享屏幕', 'Share screen', '画面を共有'],
  'stop_share': ['停止共享', 'Stop sharing', '共有を停止'],
  'camera': ['打开摄像头', 'Turn on camera', 'カメラをオン'],
  'stop_camera': ['关掉摄像头', 'Turn off camera', 'カメラをオフ'],
  'share_failed': ['开不了：{e}', 'Couldn’t start: {e}', '開始できませんでした：{e}'],
  'id_changed': ['加密身份变了，已暂停加密通信，点这里核对', 'Encryption identity changed, encrypted chat paused. Tap to verify', '暗号化 ID が変わったため暗号化通信を停止中。タップして確認'],
  'verify_title': ['核对安全码', 'Verify safety code', '安全コードの照合'],
  'verify_body': ['{x} 的加密身份变了：可能是换了设备（比如用手机登录），也可能有人冒充。', '{x}’s encryption identity changed. They may have switched devices (for example, signed in on a phone), or someone may be impersonating them.', '{x} の暗号化 ID が変わりました。端末を変えた（スマホでログインしたなど）か、誰かがなりすましている可能性があります。'],
  'verify_how': ['请通过电话、当面或别的可靠方式，和 {x} 核对下面的数字：两边看到的一致，就是本人。', 'Compare the numbers below with {x} by phone, in person or another way you trust. If you both see the same numbers, it’s really them.', '電話や対面など信頼できる方法で、下の数字を {x} と照合してください。両方で同じなら本人です。'],
  'their_code': ['{x} 的安全码', '{x}’s safety code', '{x} の安全コード'],
  'my_code': ['我的安全码', 'My safety code', '自分の安全コード'],
  'my_code_desc': ['别人核对你的身份时，把这串数字念给对方。换设备或重装后会变。', 'Read these numbers to someone who is verifying you. They change on a new device or after reinstalling.', '相手があなたを確認するときに読み上げてください。端末を変えたり再インストールしたりすると変わります。'],
  'verify_where': ['{x} 可以在 VOC 的设置里看到自己的安全码（电脑：设置 → 加密；手机：设置 → 我的安全码）。', '{x} can find their own code in VOC settings (computer: Settings → Encryption; phone: Settings → My safety code).', '{x} は VOC の設定で自分のコードを確認できます（PC：設定 → 暗号化、スマホ：設定 → 自分の安全コード）。'],
  'trust_ok': ['一致，信任', 'They match, trust', '一致したので信頼する'],
  'later': ['以后再说', 'Not now', '後で'],
  'retry': ['重试', 'Retry', '再試行'],
  'copy_log': ['复制诊断日志', 'Copy diagnostic log', '診断ログをコピー'],
  'copy_log_desc': ['出问题时复制下来发给开发者（不含聊天内容和授权码）', 'Copy it and send it to the developer when something goes wrong (no chat messages or access codes)', '問題があるときにコピーして開発者に送ってください（チャット内容やコードは含みません）'],
  'copied': ['已复制', 'Copied', 'コピーしました'],
  'about': ['VOC 手机版 · 语音、文字聊天、屏幕共享、摄像头、看别人的共享。', 'VOC for phones · voice, text chat, screen sharing, camera and watching shares.', 'VOC モバイル版・音声、テキストチャット、画面共有、カメラ、共有の視聴。'],
};

String t(String key, [Map<String, Object> args = const {}]) {
  final row = _t[key];
  var s = row == null ? key : row[lang.index];
  args.forEach((k, v) => s = s.replaceAll('{$k}', '$v'));
  return s;
}
