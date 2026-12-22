# Roku 电视控制与直播核验

目标设备：家中 43 英寸 MAGNAVOX Roku TV；历史 ECP 地址 `http://10.0.0.35:8060`，**每次必须确认实际地址**。Neo Roku 应用 ID `dev`。播放脚本：`<skill-root>/scripts/agent_to_roku.py`。

## 开机和播放

1. `GET /query/device-info` 的 `power-mode` 显示 `PowerOn`：不要再发 `Power`；`DisplayOff`／`PowerOff` 且设备可达：`POST /keypress/Power`，轮询至 `PowerOn`。ECP 无响应时检查本地网络和设备 IP；Wake-on-WLAN 只使用已验证的设备配置，不能臆测 MAC 地址。
2. 搜索影片使用 WebHelm `iyf search`；剧集使用 `iyf episodes` 获取真实 `show_id`／`episode_id`。再通过 `agent_to_roku.py --show ID --episode ID --title TITLE --media-type movie|episode|series` 播放。脚本按 Neo App 当前状态选择 `/input` 或 `/launch/dev` 并校验播放进度增加。
3. 仅在用户授权控制当前播放时才可 `POST /keypress/Right`／`Left`。Neo Roku 影片每次调整约 30 秒，使用 `GET /query/media-player` 的 `position`（毫秒）计算与核验，目标是接近用户指定的时间而非固定次数。误差、缓冲延时要如实报告；不得对直播快进。
4. `Back` 退出当前视频，`Power` 会影响电视电源；“结束助手”**两者都不应调用**。用户正在看电影并要求“不动电视”时，不执行任何 Roku 控制或设备测试；仅在电脑侧搜索、检查候选 URL，待用户明确允许后才将修改上线。

## 直播源可信度

- 首先核对当天的 CCTV-5 官方节目表 `https://sports.cctv.cn/epg/index.shtml` 和官方观看页 `https://tv.cctv.com/live/cctv5/`，不要凭节目主题推断“旧比赛”。例如 2026-11-07 北京时间 23:00 的节目安排为 2026/27 英超阿森纳对赫尔城；看到这场比赛本身并非错误源证据。
- 第三方直播源的 `m3u8` 可解码、CCTV-5 台标和节目内容相符，只证明候选可能正确；还需验证直播与当地节目时间是否同步。没有完成时只能报告“候选，未确认时效”。
- 2026-11-07 Neo Master 上可解码的候选：`http://38.75.136.137:98/gslb/dsdqpub/cctv5hd.m3u8?auth=testpub`，抓帧出现 CCTV-5 台标与 2026/27 英超节目；**未验证零延迟、可靠性、持续授权或 Roku 兼容性，未部署到用户电视**。历史用源 `http://107.150.60.122/live/cctv5hd.m3u8` 也显示同场比赛但画面进度不一致。随时可能失效，不要将 URL 作为永久可靠源。
