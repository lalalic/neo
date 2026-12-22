---
name: play-to-roku
description: 通过 WebHelm 站点 Actions 搜索影视与音乐并在 Neo Roku 或 Spotify 官方播放器中播放。影视走 iyf.tv，歌曲、歌手、专辑及用户个人歌单走已登录的 Spotify Web。
requires:
  skills:
    - daemon-service-manage
    - webhelm
---

# Play to Roku

目标：**正确路由媒体意图 → 通过对应 WebHelm Action 获取真实结果 → 在受支持的播放器中启动 → 验证实际结果**。

所有网站行为都由 WebHelm Platform Actions 实现。本 Skill 只负责选择 Action、确认作品和目标设备、调用播放与检查结果。**不要**在本 Skill 中编写站点 DOM 选择器、复制浏览器脚本、直接抓取 Spotify API／IYF 页面或回退旧的 Safari AirPlay 流程。

## Service and source

本 Skill 同时拥有 Rust 后端、Roku channel、控制与部署工具。查看 [服务管理与发布](references/service.md)；使用当前 Skill 所在路径作为 `<skill-root>`，执行脚本前设置 `SKILL_ROOT` 为该绝对路径，不要依赖旧工作目录。

## 1. 媒体路由

| 意图 | WebHelm Platform Action | 后续 |
| --- | --- | --- |
| 电影／剧集／动画／纪录片／短剧 | `iyf search` | 选择 `show_id`，剧集用 `iyf episodes` |
| 歌曲／歌手／专辑／主题曲／配乐 | `spotify search` | 选择经验证的 Spotify 官方作品 URL |
| 我的歌单／我的收藏 | `spotify library` | 只使用 Your Library 列出的 URL |
| 播放已选 Spotify 歌单或歌曲 | `spotify play` | `confirm_playback: true`，核验 Web 播放器；Roku 输出须独立核验 |
| 影片和音乐混合请求 | IYF + Spotify 各自 Action | 分别执行，不混用结果 |
| 用户明确指定其他平台 | 用户指定的来源 | 不静默换站 |
| “播这个”但无法判断媒体类型 | 暂不搜索 | 先依据上下文确定，仍不明确则询问 |

**电影主题曲按音乐处理**，不能走 IYF；**个人歌单不能用 Spotify 公共搜索结果冒充**。已存在的 WebHelm Action 为默认行为；不得改用原始浏览器命令来重新实现相同的搜索。

## 2. WebHelm 调用契约

遵守现有 `neo bootstrap` 及 `webhelm` Skill；读取 Action 源定义以确认当前参数和返回值：

```sh
webhelm platform profile iyf
webhelm platform profile spotify
webhelm platform source iyf search
webhelm platform source iyf episodes
webhelm platform source spotify library
webhelm platform source spotify search
webhelm platform source spotify play
```

对于单步操作优先 `--auto-session`，WebHelm 负责创建并回收会话。多步操作可由调用者持有 `session-id`，使用完必须 `session stop`。实际调用例子：

```sh
webhelm platform run iyf search --auto-session --config /tmp/iyf-query.json
webhelm platform run iyf episodes --auto-session --config /tmp/iyf-episodes.json
webhelm platform run spotify library --auto-session
webhelm platform run spotify search --auto-session --config /tmp/spotify-query.json
```

参数文件例子：`{"query":"沙丘"}`、`{"show_id":"xKLAIe7Zrp6"}`、`{"query":"Lonely People"}`。这些是**格式示例**；实际结果要从刚刚执行的 Action 返回值读取。

Spotify 播放 Action 要求明确播放意图和经核对的官方 URL：`{"url":"https://open.spotify.com/collection/tracks","confirm_playback":true}`。不得提取 Spotify 音频流、Cookie 或令牌；不自动修改歌单。

## 3. 目标设备和播放验证

影视：IYF Action 返回经网站确认的 `show_id`／`episode_id` 后，Neo Master 可调用当前已验收的 **Agent → Roku Deep Link** 控制脚本：

```sh
python3 "$SKILL_ROOT/scripts/agent_to_roku.py" --show xKLAIe7Zrp6 --episode fcQyIHpDEL0 --title '沙丘：预言 - 01'
```

以上 ID 仅是示例；真实任务必须把刚刚由 `iyf search` 和 `iyf episodes` 返回的 ID 填入。脚本自动检查 Roku 电源、唤醒、选择 `/input` 或 `/launch/dev`，并以 Roku 视频状态及**前进的真实播放进度**判定结果。若返回 `verified_playing:false`，不许声称已播放。详见 [IYF/Roku 参考](references/iyf-roku.md)。

音乐：Spotify Web Action 只保证官方 Web 播放器。用户要求 Roku 扬声器时，须在 Spotify Connect 或 Roku 官方 Spotify 客户端中实际选中电视并核验。**若 Spotify Connect 没有 Roku，必须报告设备不可用；不可声称 Spotify Web 音频在电视播放。**详见 [Spotify Web 参考](references/spotify-web.md)。

结果分层：`search_found`（真实来源确认）、`launch_accepted`（已发起启动）、`playing_verified`（播放器有证据正在播放）。任何中间层都不能冒充最终播放成功。网络／设备离线、未登录、内容受限、版权／DRM 不支持时给出明确原因。

## 4. 电视开关、播放进度和不打扰观看

当用户说“打开电视”“在 Roku 的 Neo App 里播放”“快进到一分半”或“你自己关了”时，区分**电视电源／播放内容／进度／助手会话**：

- **开电视**：查 Roku ECP `/query/device-info` 电源状态；已经 `PowerOn` 则勿发 `Power`。待机时优先使用已验证的唤醒方式，再确认状态。ECP 无响应应先核对地址／连接；不要把发出指令当作开机成功。
- **电影**：“Roku 的 Neo App”指电视原生 Neo 应用；按 `iyf search` → `iyf episodes` → `agent_to_roku.py` → 播放状态与进度验证，不能只打开网页或复用过期的签名流。
- **定位进度**：`Right` 和 `Left` 各快进／快退约 30 秒。从 `/query/media-player` 读取真实位置并计算按键次数；例如从 0:00 到 1:30 按三次 `Right`，从 1:00 到 1:30 只按一次。读回进度并纠偏；直播不支持快进。
- **停止范围**：“关电视”才操作电源；“退出影片”才操作播放／`Back`；“你自己关了／不用你了”只结束助手对话，**不触碰正在播放的电视**。用户说“我正在看电影，别动电视”，之后查片源或更新 Skill 只能通过独立计算机／网络完成，不调用 Roku ECP 控制、不推送片源、不切台、不暂停、不结束播放；待用户明确批准再部署或测试。
- **直播源验真**：能打开 URL、看到台标或出现 `play` 均不能单独证明是该频道的当前直播。必须比对日期对应的官方节目表、画面内容和实际时间进度，并区分“节目相符”“播放可用”“时效已验证”。未经确认不要替换 Roku App 现有源。

具体 ECP 操作和只读检查见 [Roku 控制参考](references/roku-controls.md)。本 Skill 不在助手会话结束时自动关电视。

## 5. 测试

能力测试位于 [evals](evals/cases.json)，涵盖影视、主题曲、个人歌单、混合请求、Spotify Connect 不可用及 Roku 离线等。实现／浏览器回归分别在 WebHelm Actions checkout 的 `platforms/iyf/tests` 和 `platforms/spotify/tests`。查看 [站点 Action 接口参考](references/actions.md)。
