# IYF → Neo Roku

**网站搜索必须使用 WebHelm Action**。不要在 Skill 中重新编写网页搜索：

- `iyf search`：输入作品名称，返回经网页链接确认的 `show_id`、标题、URL。
- `iyf episodes`：输入 `show_id`，返回真实的 `episode_id` 与 `/play/{show_id}?id={episode_id}` 链接。
- `iyf find` 只是向后兼容 `iyf search` 的别名。旧版只在首页搜索的逻辑已废弃。

Neo Master 项目：`<skill-root>`；局域网后端曾为 `10.0.0.111:8788`，应每次检查。服务提供 `/health`、`/play?show=<id>&id=<id>` 等接口，负责 HLS 地址解析。WebHelm 站点 Action **查找内容**，Neo 后端 **解析可播放地址**，Roku 原生应用 **播放媒体**，职责分离。

Roku ECP 为 `10.0.0.35:8060`；使用时重新核对网络地址与电源。**Neo 1.0.21** 已实装 Deep Link，支持 `contentId=iyf:<show_id>:<episode_id>` 与 `mediaType=movie|episode|series`，通过 `supports_input_launch=1` 接受运行中 `/input` 事件，也能从 Home `/launch/dev` 冷启动直播放。

真实设备验收（2026-11-04）：《沙丘：预言》第一集通过 `/input` 播放、第二集通过 `/launch/dev` 冷启动播放，均经 ECP 媒体状态 `play` 和播放进度增加确认。脚本 `python3 "$SKILL_ROOT/scripts/agent_to_roku.py"` 使用校验过的 IYF ID，默认校验实际播放；请查看 `--help`，不要将 arbitrary URL、未经核验的 ID 或机密信息传给 Roku。

Roku 因待机不响应时可使用设备支持的 Wake-on-WLAN；本机已进行真实唤醒验证。后续具体场景仍需检查设备状态。单纯 ECP 200／204 **不等于播放成功**，以脚本返回的 `verified_playing` 为准。
