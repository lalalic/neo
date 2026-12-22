# WebHelm Action 调用规范

WebHelm Actions 的唯一源码位置：Neo Master `~/.local/webhelm/platforms/`，运行时按 `webhelm platform source PLATFORM ACTION` 读取，而不是从本 Skill 复制站点逻辑。

| 行为 | 调用 | 配置 |
| --- | --- | --- |
| IYF 搜索影视 | `webhelm platform run iyf search --auto-session --config FILE` | `{"query":"沙丘"}` |
| IYF 列出选集 | `webhelm platform run iyf episodes --auto-session --config FILE` | `{"show_id":"xKLAIe7Zrp6"}` |
| Spotify 我的歌单 | `webhelm platform run spotify library --auto-session` | 无 |
| Spotify 搜音乐 | `webhelm platform run spotify search --auto-session --config FILE` | `{"query":"Lonely People"}` |
| Spotify 官方 Web 播放 | `webhelm platform run spotify play --auto-session --config FILE` | `{"url":"https://open.spotify.com/collection/tracks","confirm_playback":true}` |

**解析结果应优先读取 WebHelm action 的 `result.value`，不要解析 CLI 的 stdout 字符串作为唯一证据。**

2026-11-04 真实操作证据：IYF 搜索“沙丘”匹配 5 部影片，沙丘：预言列出 6 集；Spotify 已登录的 Your Library 读取到真实的个人歌单链接；Spotify 搜索“Lonely People”返回歌曲等官方链接。Spotify Connect 当时显示 **No other devices found**，故不能报告 Roku 上已播放 Spotify。

关于播放权限：Spotify Play Action 仅操作 Spotify 官方 Web UI；不解析或转发其音频，不自行注册 Spotify 设备。IYF 的 Web 影视搜索结果只是影片与集数元信息，Agent → Roku 直播放须通过 Roku 端实现并验证。

测试位于 WebHelm checkout：`npm test`。新增 Actions 的单元用例分别位于 `platforms/spotify/tests/actions.test.mjs` 与 `platforms/iyf/tests/actions.test.mjs`。
