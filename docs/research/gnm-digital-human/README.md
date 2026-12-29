# GNM 数字人、直播与动作复刻：技术研究与建议

日期：2026-12-29。范围：公开代码、权重及合成几何实测；不是产品上线或真实直播测试。无个人照片、付费 API、GPU 租赁、生产代码改动。Neo Master Apple M3 16GB 仅是研发基线；iPhone 性能未测。Life Story 用户只有 iPhone + 产品托管服务，不要求自备电脑。

## 核心结论

**GNM 是数字人的通用人体参数模型和动画接口，不是生成最终视频的数字人模型。** 一次创建身份资产，实时或离线复用动作。将感知（摄像头/视频/音频）、数字人模型和渲染彻底分开。关键收益：动作、语音和角色可以分别制作、更换与重复使用；常规流式动画不需要每帧调用生成式视频 GPU。

Google 12 月 17 日发布 Head Prediction，12 月 21 日发布 Body Preview。这与 Neo 先前只测试 GNM Head 的状态不同。参考 [主页](https://google.github.io/GNM/index.html)、[源码](https://github.com/google/GNM)、[Head 技术报告](https://arxiv.org/abs/2607.23687)。

| 模块 | 现在有的能力 | 不能假设的能力 |
|---|---|---|
| GNM Head | 17,821 顶点；253 身份、383 表情、4 关节；眼球、牙齿、舌头 | 不自动生成发型、肤质、服装或完整照片级分身 |
| GNM Body Preview | 37,105 顶点、74,000 三角面、352 身份参数、383 表情、64 控制骨骼及 24 扭转辅助关节 | 尚无训练姿势修正，极端动作可能塌陷穿插；当前没有发布全身视频反推器 |
| Head Prediction | GLR 729 面部关键点；GMR 初始头形/表情/姿态；JAX 时序拟合；68 OpenXR 面部语义值 | 不是全身动捕，也不承诺整条高精拟合链 30fps |
| OpenXR 转换 | 383→68 学习映射、68→383 正则化线性投影 | ARKit 52 不是 OpenXR 68；差异表情需校准，不能按数组索引直接转 |

Body 与 Head 表情基底兼容，但身份基底不同。Head 253 系数不能直接复制到 Body 352 或其 face residual。必须共同拟合或通过几何约束重新投影。Head 与 Body 旋转参考系也不同，分别为 world-aligned、bone-aligned，必须显式转换参考系/米制/手性。源：[Body guide](https://github.com/google/GNM/blob/main/gnm/shape/README_BODY.md)、[Prediction guide](https://github.com/google/GNM/blob/main/gnm/prediction/README.md)、[Conversion guide](https://github.com/google/GNM/blob/main/gnm/shape/conversion/README.md)。

## 真实验证：生成几何并复用同一动作

Google upstream commit aa3c1150a8b0ab75304cd8784a840accb5a47f0c，HF google/gnm-v4 revision 8d61589，三个 NPZ 与官方 SHA256 清单一致。使用已有 Python 3.12.12 / NumPy 2.5.5，两线程环境。在合成头像/体型上复放同一序列（头转、手臂/肘/手指、面部），65 帧中丢弃前 5 帧，逐帧验证两身份输出有限且确定，计算仅单角色 shape forward，未包括预测、材质、渲染、相机或编码。

| 实测 | Head | Body |
|---|---:|---:|
| 权重磁盘大小（官方） | 53.8 MB | 78.7 MB |
| 模型加载 | 0.154 s | 0.299 s |
| 60 帧中位数 | 3.01 ms | 6.83 ms |
| 60 帧 P95 | 3.61 ms | 7.83 ms |
| 进程峰值 RSS | 257 MB | 529 MB |
| 序列的最大顶点位移 | 25.7 mm | 145.6 mm |
| 同一动作、另一身份最大差异 | 5.26 mm | 19.97 mm |

第二项实测：官方 33.6 MB OpenXR Head 载入后，68→383 投影准备 0.194s；1,000 次转换中位数 0.00133ms；P95 0.00150ms。合成张嘴、左微笑和左闭眼组合，相对原生 OpenXR 变形的头部顶点 RMS 差异 0.916mm，转换后的 Body 表情最大位移 23.49mm。说明一套语义控制能驱动新 Body；**不是**实拍动作提取、自然表情或真人身份精度的验证。复现见 benchmark.py、projection.py 与 results.json。

此前 Neo Studio 在 M3 对单张虚构概念图的旧 GMR/检测管道实测约 3.24–3.96s/帧，约 0.26fps；另一个现有 MediaPipe + Three.js 单头浏览器合成视频测试接近 30fps。这些是不同链，不可混淆。新版官方 GLR edge_xxs 约33MB，高精 GLR约1.6GB，GMR约1.9GB，OpenXR 学习映射约2.7MB。新版完整时序预测、真机和网络性能均未测。

## 推荐统一资产与动作层（沿用 Neo Live3D）

已有 neo-live3d 将静态 GLB/OBJ 等变成角色，给 Studio Live head.glb、Web/Sprite avatar.glb、iOS RealityKit avatar.usdz，manifest 描述骨骼、ARKit 形变、visemes、动作 clips 与校验。NeoX Sprite Studio 已有 Rodin 概念图→带纹理 GLB，现有 Live 页面使用 MediaPipe 而非 GNM；原 GNM 头拟合因无纹理且通用成人脸曾被替换。**不要恢复旧的 GNM 灰白头像当最终图像。** GNM 接在身份/骨骼标准与高精动作录制支路，用现有 Live3D 资产路径，不另造 Studio、角色库或视频合成框架。

```text
person photos (consented) / original character design
    -> once: shape fitting + appearance/hair/clothes + retarget rig
    -> AvatarAsset (neutral mesh, skeleton, textures, face shapes, license)
video/camera -> tracking / offline fit -> MotionClip
audio/text  -> TTS + phoneme/viseme timeline + gesture cues -> MotionClip
    -> retarget & blend, same AvatarAsset on every output
    -> local iPhone Metal/RealityKit / WebGL / offline quality renderer
    -> preview, LiveKit/WebRTC, platform-supported stream, Markcut render
```

### AvatarAsset

- 身份 shape 固定；输入正面、两侧和中性表情，优先用获授权本人素材。仅照片也可初拟合但不可声称精确还原背脸、发型/皮肤。真实纹理来自授权多视图烘焙或单独的形象生成/艺术制作；服装、头发独立 mesh/材质/蒙皮。选择 Memoji 式风格或照片级目标，后者质量风险更高。
- 绑定 GNM 参考骨架并保留源模型校验；可对 Rodin 或专业 rig 做映射，而不要求角色 mesh 与 GNM 同拓扑。面部 morph 先选择可控的 52 ARKit / 68 OpenXR 语义子集；高精导出再保留原383轨。iOS 打包角色资产/LOD，而非默认把所有 383 个全身稠密 basis 和 Python/JAX 放进手机。原始 float32 全身383×37105×3 约170.5 MB 未压缩，实际稀疏/局部表情和GPU skinning 可缩减，必须实测。
- 原身份与 appearance 不进 motion 包；manifest 含 avatar_id/rig_version、rest pose、joint name + axes、材质、morph 名、model/checkpoint SHA、授权范围与可删除性。GLB 与 USDZ 导出保持动作、权重、骨骼转换验证。[glTF 规范](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html)。

### MotionClip / MotionFrame（拟议）

统一 source、timebase、骨骼 rig schema、fps、局部四元数/可交换 GNM rotation representation、root translation meters、semantic face weights（OpenXR68 或 ARKit 显式映射）、可选 PCA383、eye-gaze、手指、缓存音轨/viseme、confidence/valid mask、contact flags、来源与授权。录制保留原始动作流和编辑版本，clip 可裁剪/循环、混合和速度变化，JSON manifest + compact binary。直播通过统一时钟/序列号/插值与掉包策略传输，不发送每帧完整 mesh 或每帧照片。

简单量级：64×3 axis-angle + 3 root + 68 face = 263 float/帧；30fps、FP16 原始约15.8kB/s（126kbps，~56.8MB/h），不含网络头、声轨、压缩和质量/坐标数据。这是设计估算，不是已达成带宽。大幅降低网络需求的前提是接收端能够本地渲染；对平台直播仍渲染视频编码。

## 场景一：数字人视频（文字/音频/直接表演）

- 录音驱动：真实录音或已授权声线 TTS 输出音频，按字词/音素时序输出 viseme，眼神、头、手势由录制动作片段和状态机表达。GNM 没有音频驱动器；先用现有 Live3D viseme，后续评测多语言音频→表情。NVIDIA Audio2Face-3D SDK 是 CUDA 候选，需要另核权重/模型商用许可及普通话、粤语、四川话精度，不是手机已支持。
- 高质量口播可由同一 avatar + 背景 + motion 离线渲染，并调用 Markcut 的视频/画中画/字幕层。已经验证的 MuseTalk 路径继续保留，适合原始真人视频只改嘴型/音轨并保留原房间、衣服、身体，而不是换身份、姿势和场景。HappyWan 类生成式视频可用于短高质量镜头，成本和可控性独立衡量；不是直播常驻引擎。
- Life Story 用户只要手机：本地创作和预览；低端设备不满足首选质量则经用户授权交由托管服务渲染。绝不要求用户启动开发 Mac。

## 场景二：真人驱动直播 / AI 自动直播

1. 真人驱动：iPhone TrueDepth/ARKit 人脸检测（首选近景），或当前浏览器 MediaPipe Face，直接驱动角色表情；必要时 ARKit 语义→OpenXR 映射并调用已有官方线性投影。身体直播用单相机 MediaPipe Pose + Hand（分别33身体点、每手21点）加 IK 解算；多个模型跨坐标及镜像校准，或用 iPhone 后摄 ARKit BodyTracking。不能因为前摄 FaceTracking 和后摄 BodyTracking 都存在，就假定同一 iPhone 同时可靠获取全身、精细脸及手；单镜头整合模式必须真机验证。
2. AI 主播：用户批准脚本/商品事实 → STT/评论与上下文 → LLM 编排话术及动作 cue → 流式 TTS + viseme → 同一 3D 角色。状态机 idle/talk/listen/show/point/hold、可选动作库、优先级/中断与安全待机；主播可以换衣服、换场景、换语言，音轨与嘴形始终走同一时钟。没有网络或模型超时显示真实的待机/停播状态。需要明确合成身份和遵守平台当前直播规则，不在研究阶段真发布。
3. iPhone 本地渲染输出 WebRTC（例如 LiveKit，自管或正式托管）共享到自己直播间；面向社媒另做平台授权的 RTMP/直播入口，不假定某个平台向所有账号开放推流码或允许自动主播。需有断线、重新加入、音视频同步和温度降级。后端只处理需要的任务，不传原始镜头给公共站点。
4. 验收目标（不是实绩）：720p30 持续 30 分钟、端到端动作到本地预览 P95 <100ms、网络播放延迟单列、AV 偏差绝对值 <80ms、不会泄漏真人背景/原始视频、失踪/过热/掉网能停播或降级。追踪+渲染+编码总帧预算 33.3ms；6.83ms shape math 只是其中之一。
来源：[Apple Face tracking](https://developer.apple.com/documentation/arkit/arfacetrackingconfiguration)、[Apple Body tracking](https://developer.apple.com/documentation/arkit/arbodytrackingconfiguration)、[MediaPipe Face](https://developers.google.com/edge/mediapipe/solutions/vision/face_landmarker)、[Pose](https://developers.google.com/edge/mediapipe/solutions/vision/pose_landmarker?tab=iOS)、[Hand](https://developers.google.com/edge/mediapipe/solutions/vision/hand_landmarker)、[LiveKit](https://docs.livekit.io/transport/media/publish/)、[Audio2Face SDK](https://github.com/NVIDIA/Audio2Face-3D-SDK)。

## 场景三：Clone Actions，录一次动作复用所有角色

**最值得做的差异化**：iPhone 拍一个10秒真实表演（说话、点头、举手、指向、挥手、转身），转成独立动作资源；用不同角色播放同样动作，可以编辑关键帧、调整节奏或替换语音。对家庭历史可由用户演示简单动作并由不同人物形象演绎，注明重演，不冒充历史原片。

- Lite 动捕：同一视频帧→Face/Pose/Hand，脸转语义权重、身体通过骨架方向与 IK 求局部旋转，手用于手指约束。中立姿势校准比例，解歧义轴向 twist、相机运动、可见性；局部 Quaternion 连续插值，足底接触/地面约束，避免脚滑。33+21 关键点不是直接的64关节角。遮挡、背身、接触道具无法由普通单目可靠恢复时标记置信度/待修。
- Pro 动捕：头部 GNM GLR+GMR 时序拟合；全身另评估视频时序动捕模型，再将关节/表面结果重定向 GNM，无需把对方的受限网格或权重随商品分发。例 [ExMR](https://github.com/twehrbein/ExMR) 的完整模型依赖另行检查 SMPL-X/SAM 等第三方许可，不因仓库开源就直接商用；当前选择先做 MediaPipe 路径。电影级动作碰撞/接触与衣物变形再加后处理。
- 资产与动作不绑定：保存 source space、时间和原始视觉证据（仅用户私有）；应用目标体型和关节 frame、不同骨长归一化，并重做末端/地面约束。相同动作并不等于所有身体关键点的绝对世界坐标一致。若必须复刻与具体商品接触，定义 prop anchor，要求标定及人工审核。
- MVP 验收：10秒允许素材单人全身、明确动作，自动产生 motion asset；重放给两个不同体型/外观的角色，同一动作事件与音频时间匹配；报告手/脚/头误差、掉帧、可见度、自然度（人工评审）及 iPhone 端 FPS。现有实测只验证了**合成关节序列**，还没完成真实视频到动作提取。

## 研发和商业路线

P0（先做）把已有 Live3D 角色加载器变成可记录/回放的 Motion Studio；一段自拍只经授权后测试，优先使用公开/自制合成片段开发。将 GNM Body 作为共同高精标准，先验证站立、点头、招手和嘴形；展示两个角色用同一 clip。通过才进入 P1。

P1 连接现有 Studio Live，将 iPhone 本地面捕、动作库/viseme 驱动、可选 WebRTC 输出集成，真实用户不依赖 Mac。验证 iPhone 17 在30分钟热状态性能和闭环音视频。在系统外不强求 GPU 常驻。

P2 Neo 托管服务提供可选高精 fitting、纹理/形象构建、离线视频生成、异步工作队列；产品客户走产品后端 (Qili Infrastructure 与 Neo Personal 明确分界)，开发期可用 Neo Compute，不暴露私人 Neo Master、个人 Dots、CLI 或 GPU 凭据。保留 Neo Live3D/Markcut 接口，云费用按实际 provider 用量，首100 credits、本机同等云任务价格1/10的计费沿用 Life Story 方案，本地实时动画不应按 GPU 视频秒计价。租 GPU/直播流量的实际价格须核实并获审批；本次模型几何测试未产生付费推理。

授权：GNM 代码/发布模型 Apache2，包含许可证与归属；个人形象和声音复制独立需要授权，尤其家庭人物、直播角色。不得把模型非唯一识别性质当作同意或匿名化。个人原始素材默认在设备；需求云端时只上传授权片段，限定用途/删除策略。发布/直播、第三方调用、付费、生产部署另行授权。

## 验收状态

- PASS: Google Body 与 OpenXR 权重实际下载、官方哈希校验、模型装载、60帧 Head＋Body 合成演化、两身份共享序列、OpenXR→PCA→Body 真实转换。
- TODO: 真实公开/获授权视频的采集到 clip，ARKit→OpenXR 校准、身体/手指重定向、带纹理完整角色、iPhone live＆录像、WebRTC 流、连续30分钟与音画时序真测。
- 不替换线上 Studio、Neo Live3D 或 MuseTalk；不要求生产用户拥有 Mac/PC。

## 复现

使用独立测试目录，检出上文 Google GNM commit，根据其官方安装说明安装 Shape 依赖（Python 3.12+，NumPy backend）。从 [官方模型 revision](https://huggingface.co/google/gnm-v4/tree/8d61589/v4_0) 下载三份 NPZ 和 checksums.sha256，运行 shasum -a 256 -c checksums.sha256。保持模型权重在私有缓存，不提交 Git。将 GNM_LAB 设置为权重所在文件夹、GNM_HEAD 设置为 gnm_head.npz 完整路径，PYTHONPATH 指向检出的 upstream，使用已经配置的独立 Python 环境：

```sh
OPENBLAS_NUM_THREADS=2 OMP_NUM_THREADS=2 python -B benchmark.py head
OPENBLAS_NUM_THREADS=2 OMP_NUM_THREADS=2 python -B benchmark.py body
OPENBLAS_NUM_THREADS=2 OMP_NUM_THREADS=2 python -B projection.py
```

不使用摄像头或个人资料，输出只是合成模型数值与运行时间。
