# Spotify Web — 登录账户及 Action

- 搜索个人歌曲、专辑与主题曲：`spotify search`。
- 读取真实的 **Your Library**：`spotify library`。当前用户的 WebHelm 托管 Chrome 曾在 2026-11-04 验证已登录；状态可能过期，Action 会重新检查。
- 已确认的歌曲／歌单播放：`spotify play`，必须使用合法 `open.spotify.com` URL 且带 `confirm_playback:true`。Action 会操作 Spotify 官方 Web UI 并检查当前浏览器播放器状态；**不是 Roku 音频投送**。
- 如果个人库内条目标为 `available:false`，不允许声称可播放。不要用公共同名列表冒充用户自己的歌单。
- Spotify Connect 目前只找到 **This web browser**，显示 **No other devices found**。要让 Roku 发声，需要在官方 Spotify 应用及 Connect 中实际看到 Roku 设备并选择，不能提取 Spotify 私有音频 URL。
- 所有站点 DOM／交互实现仅在 WebHelm `platforms/spotify/actions/`，本 Skill 不自定义选择器。参数及 E2E 测试参见 [Action 接口](actions.md)。
