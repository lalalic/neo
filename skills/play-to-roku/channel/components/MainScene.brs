sub init()
    m.tabSearch = m.top.findNode("tabSearch")
    m.tabMovies = m.top.findNode("tabMovies")
    m.tabTV = m.top.findNode("tabTV")
    m.tabLive = m.top.findNode("tabLive")
    m.tabPhotos = m.top.findNode("tabPhotos")
    m.tabUnderline = m.top.findNode("activeTabUnderline")
    m.message = m.top.findNode("message")
    m.section = m.top.findNode("section")
    m.heroPoster = m.top.findNode("heroPoster")
    m.heroTitle = m.top.findNode("heroTitle")
    m.heroMeta = m.top.findNode("heroMeta")
    m.heroDescription = m.top.findNode("heroDescription")
    m.video = m.top.findNode("video")
    m.playerBanner = m.top.findNode("playerBanner")
    m.playerTitle = m.top.findNode("playerTitle")
    m.seekNotice = m.top.findNode("seekNotice")
    m.playerBannerTimer = m.top.findNode("playerBannerTimer")
    m.playerBannerTimer.observeField("fire", "onPlayerBannerTimeout")
    m.seekProgress = m.top.findNode("seekProgress")
    m.seekDirection = m.top.findNode("seekDirection")
    m.seekTimes = m.top.findNode("seekTimes")
    m.seekFill = m.top.findNode("seekFill")
    m.seekProgressTimer = m.top.findNode("seekProgressTimer")
    m.seekProgressTimer.observeField("fire", "onSeekProgressTimeout")
    m.video.observeField("position", "onVideoPosition")
    m.seekTargetSeconds = invalid
    m.seekIsPending = false
    m.request = m.top.findNode("request")
    m.tileGroups = []
    m.tileFocuses = []
    m.tilePosters = []
    m.tileTitles = []
    for i = 0 to 5
        idx = Str(i).Trim()
        m.tileGroups.push(m.top.findNode("tile" + idx))
        m.tileFocuses.push(m.top.findNode("tileFocus" + idx))
        m.tilePosters.push(m.top.findNode("tilePoster" + idx))
        m.tileTitles.push(m.top.findNode("tileTitle" + idx))
    end for
    m.dialog = CreateObject("roSGNode", "KeyboardDialog")
    m.dialog.title = "Search by Pinyin (e.g. sha qiu)"
    m.dialog.buttons = ["Search", "Cancel"]
    m.dialog.observeField("buttonSelected", "onSearch")
    m.video.observeField("state", "onVideoState")
    m.request.observeField("response", "onResponse")
    ' The photo list uses a separate Task: a completed POST Task cannot safely
    ' re-enter its own run state directly from its response observer.
    m.photoRequest = m.top.findNode("photoRequest")
    m.photoRequest.observeField("response", "onPhotoResponse")
    m.photoPending = ""

    m.top.observeField("externalContentId", "onAgentDeepLink")
    m.base = "http://10.0.0.111:8788"
    m.activeTab = 1
    m.lastCategory = 1
    m.mode = "home"
    m.pending = "home"
    m.homeItems = []
    m.liveItems = []
    m.photoAlbums = []
    m.photoAlbumId = "favorites"
    m.photoItems = []
    m.photoIndex = 0
    m.photoPaused = false
    m.photoViewer = m.top.findNode("photoViewer")
    m.photoMaskA = m.top.findNode("photoMaskA")
    m.photoMaskB = m.top.findNode("photoMaskB")
    m.photoImageA = m.top.findNode("photoImageA")
    m.photoImageB = m.top.findNode("photoImageB")
    m.photoViewerLabel = m.top.findNode("photoViewerLabel")
    m.photoMotionA = m.top.findNode("photoMotionA")
    m.photoMotionB = m.top.findNode("photoMotionB")
    m.photoPanA = m.top.findNode("photoPanA")
    m.photoPanB = m.top.findNode("photoPanB")
    m.photoZoomA = m.top.findNode("photoZoomA")
    m.photoZoomB = m.top.findNode("photoZoomB")
    m.photoTransition = m.top.findNode("photoTransition")
    m.photoFadeA = m.top.findNode("photoFadeA")
    m.photoFadeB = m.top.findNode("photoFadeB")
    m.photoFadeTimer = m.top.findNode("photoFadeTimer")
    m.photoFadeTimer.observeField("fire", "onPhotoTransitionDone")
    m.photoImageA.observeField("loadStatus", "onPhotoImageLoadedA")
    m.photoImageB.observeField("loadStatus", "onPhotoImageLoadedB")
    m.photoActiveSlot = -1
    m.photoIncomingSlot = -1
    m.photoNextIndex = 0
    m.photoIncomingUri = ""
    m.photoTransitioning = false
    m.lastCircleMask = -1
    m.photoMaskA.opacity = 0
    m.photoMaskB.opacity = 0
    m.photoTimer = m.top.findNode("photoTimer")
    m.photoTimer.observeField("fire", "onPhotoTimer")
    m.photoRefreshTimer = m.top.findNode("photoRefreshTimer")
    m.photoRefreshTimer.observeField("fire", "onPhotoRefresh")
    m.items = []
    m.selectedIndex = 0
    m.windowStart = 0
    m.selectedShow = invalid
    m.beforeEpisodes = []
    m.beforeEpisodesIndex = 0
    m.beforeEpisodesMode = "home"
    m.playTitle = ""
    m.history = CreateObject("roRegistrySection", "NeoPlayback")
    m.lastShow = m.history.Read("show")
    m.lastEpisode = m.history.Read("episode")
    m.lastTitle = m.history.Read("title")
    m.showTitle = m.lastTitle
    m.episodeItems = []
    m.currentShow = ""
    m.currentEpisode = ""
    m.heroPoster.uri = "pkg:/images/tile-fhd.png"
    updateTab()
    m.top.setFocus(true)
    loadUrl(m.base + "/home?refresh=1", "home")
end sub

function validIyfKey(value as Dynamic) as Boolean
    if value = invalid then return false
    if type(value) <> "roString" and type(value) <> "String" then return false
    n = Len(value)
    if n < 6 or n > 64 then return false
    chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-"
    for index = 1 to n
        c = Mid(value, index, 1)
        if Instr(1, chars, c) = 0 then return false
    end for
    return true
end function

sub onAgentDeepLink()
    content = m.top.externalContentId
    if content = invalid or content = "" then return
    if Left(content, 4) <> "iyf:" then
        m.message.text = "无效的 Agent 播放参数"
        return
    end if
    separator = Instr(5, content, ":")
    if separator <= 5 or separator >= Len(content) then
        m.message.text = "无效的影片标识"
        return
    end if
    showKey = Mid(content, 5, separator - 5)
    episodeKey = Mid(content, separator + 1, Len(content) - separator)
    if not validIyfKey(showKey) or not validIyfKey(episodeKey) then
        m.message.text = "无效的影片标识"
        return
    end if
    if m.video.visible then
        m.video.control = "stop"
        m.video.visible = false
    end if
    m.playerBannerTimer.control = "stop"
    m.seekProgressTimer.control = "stop"
    m.playerBanner.visible = false
    m.seekProgress.visible = false
    label = m.top.externalTitle
    if label = invalid or label = "" then label = "来自 Agent 的影片"
    if Len(label) > 120 then label = Left(label, 120)
    m.playTitle = label
    m.showTitle = label
    parts = label.Split(" - ")
    if parts.count() > 1 then m.showTitle = parts[0]
    m.currentShow = showKey
    m.currentEpisode = episodeKey
    m.message.text = "Agent 正在打开影片..."
    print "NEO_AGENT_DEEP_LINK requesting show and episode"
    loadUrl(m.base + "/play?show=" + showKey + "&id=" + episodeKey, "agent_play")
end sub

sub loadUrl(url as String, purpose as String)
    m.pending = purpose
    m.message.text = "加载中..."
    m.request.control = "stop"
    m.request.response = ""
    m.request.search = ""
    m.request.method = "GET"
    m.request.url = url
    m.request.control = "run"
end sub

sub postUrl(url as String, purpose as String)
    m.pending = purpose
    m.message.text = "已发送播放请求..."
    m.request.control = "stop"
    m.request.response = ""
    m.request.search = ""
    m.request.method = "POST"
    m.request.url = url
    m.request.control = "run"
end sub

sub updateTab()
    m.tabSearch.color = "0x97ABBFFF"
    m.tabMovies.color = "0x97ABBFFF"
    m.tabTV.color = "0x97ABBFFF"
    m.tabLive.color = "0x97ABBFFF"
    m.tabPhotos.color = "0x97ABBFFF"
    positions = [353, 583, 813, 1080, 1460]
    m.tabUnderline.translation = [positions[m.activeTab], 150]
    if m.activeTab = 0 then
        m.tabSearch.color = "0xFFFFFFFF"
    else if m.activeTab = 1 then
        m.tabMovies.color = "0xFFFFFFFF"
    else if m.activeTab = 2 then
        m.tabTV.color = "0xFFFFFFFF"
    else if m.activeTab = 3 then
        m.tabPhotos.color = "0xFFFFFFFF"
    else
        m.tabLive.color = "0xFFFFFFFF"
    end if
end sub

sub showCategory(categoryIndex as Integer)
    if categoryIndex < 1 or categoryIndex > 4 then categoryIndex = m.lastCategory
    m.activeTab = categoryIndex
    m.lastCategory = categoryIndex
    m.mode = "home"
    m.selectedShow = invalid
    updateTab()
    if categoryIndex = 3 then
        if m.photoAlbums.count() = 0 then
            loadUrl(m.base + "/photos/albums", "photo_albums")
        else
            m.mode = "albums"
            displayItems(m.photoAlbums)
        end if
        return
    end if
    if categoryIndex = 4 then
        if m.liveItems.count() = 0 then
            loadUrl(m.base + "/live", "live")
        else
            displayItems(m.liveItems)
        end if
        return
    end if
    groupName = "电影"
    if categoryIndex = 2 then groupName = "电视剧"
    filtered = []
    for each item in m.homeItems
        if item.category = groupName then filtered.push(item)
    end for
    if categoryIndex = 2 and validIyfKey(m.lastShow) then
        recentTitle = m.lastTitle
        if recentTitle = invalid or recentTitle = "" then recentTitle = "未命名剧集"
        filtered.unshift({kind:"recent", title:"最近观看：" + recentTitle, show:m.lastShow})
    end if
    displayItems(filtered)
end sub

sub switchCategory(delta as Integer)
    nextCategory = m.activeTab + delta
    if nextCategory < 0 then nextCategory = 4
    if nextCategory > 4 then nextCategory = 0
    if nextCategory = 0 then
        m.activeTab = 0
        updateTab()
        m.top.dialog = m.dialog
    else
        showCategory(nextCategory)
    end if
end sub

sub onResponse()
    response = m.request.response
    if response = invalid or response = "" then return
    data = ParseJson(response)
    if data = invalid then
        m.message.text = "Neo 网络响应错误"
        return
    end if
    if data.error <> invalid then
        m.message.text = data.error
        if m.video.visible then showPlayerStatus("操作失败：" + data.error)
        return
    end if
    if m.pending = "photo_selected" then
        m.pending = "photo_showing"
        fetchAlbumPhotos("initial")
        return
    end if
    if data.items = invalid then return
    if m.pending = "home" then
        m.homeItems = data.items
        showCategory(m.activeTab)
    else if m.pending = "photo_albums" then
        m.photoAlbums = data.items
        m.mode = "albums"
        displayItems(m.photoAlbums)
    else if m.pending = "live" then
        m.liveItems = data.items
        m.mode = "home"
        displayItems(m.liveItems)
    else if m.pending = "episodes" or m.pending = "history_episodes" then
        m.episodeItems = data.items
        m.mode = "episodes"
        if m.selectedShow = invalid then m.selectedShow = {title:m.lastTitle, show:m.lastShow}
        displayItems(data.items)
        if m.lastShow = m.selectedShow.show then
            for i = 0 to m.items.count() - 1
                if m.items[i].id = m.lastEpisode then
                    m.selectedIndex = i
                    renderTiles()
                    onFocused()
                    exit for
                end if
            end for
        end if
    else if m.pending = "navigate_episodes" then
        m.episodeItems = data.items
        target = -1
        for i = 0 to data.items.count() - 1
            if data.items[i].id = m.currentEpisode then
                target = i + m.episodeDirection
                exit for
            end if
        end for
        if target >= 0 and target < data.items.count() then
            showPlayerStatus("已找到 " + data.items[target].title + " · 正在加载...")
            playEpisode(data.items[target])
        else
            showPlayerStatus("无法切集：已到第一集或最后一集")
        end if
    else if m.pending = "search" then
        m.mode = "search"
        displayItems(data.items)
    else if m.pending = "play" or m.pending = "agent_play" then
        if data.items.count() > 0 then
            media = data.items[0]
            media.title = m.playTitle
            startPlayback(media)
        else
            m.message.text = "没有可播放的视频"
        end if
    end if
end sub

sub displayItems(items as Object)
    m.items = items
    m.selectedIndex = 0
    m.windowStart = 0
    if m.mode = "episodes" then
        m.section.text = m.selectedShow.title + "  /  选集"
    else if m.mode = "search" then
        m.section.text = "搜索结果  /  " + Str(m.items.count()).Trim() + " 项"
    else if m.activeTab = 3 then
        m.section.text = "iPhone 相册  /  " + Str(m.items.count()).Trim() + " 个"
    else if m.activeTab = 4 then
        m.section.text = "电视直播  /  " + Str(m.items.count()).Trim() + " 个频道"
    else
        label = "电影"
        if m.activeTab = 2 then label = "电视剧"
        m.section.text = label + "  /  " + Str(m.items.count()).Trim() + " 部影片"
    end if
    if m.items.count() = 0 then
        m.message.text = "暂无影片  /  ← → 切换类别"
        m.heroTitle.text = "Neo"
        m.heroMeta.text = ""
        m.heroDescription.text = ""
        m.heroPoster.uri = "pkg:/images/tile-fhd.png"
    else
        m.message.text = Str(m.items.count()).Trim() + " 项  /  ↑ ↓ 选择  /  OK 播放  /  电视剧首项为最近观看"
    end if
    renderTiles()
    onFocused()
    m.top.setFocus(true)
end sub

sub renderTiles()
    if m.selectedIndex < m.windowStart then m.windowStart = m.selectedIndex
    if m.selectedIndex >= m.windowStart + 6 then m.windowStart = m.selectedIndex - 5
    for i = 0 to 5
        index = m.windowStart + i
        showTile = index < m.items.count()
        m.tileGroups[i].visible = showTile
        if showTile then
            item = m.items[index]
            art = "pkg:/images/tile-hd.png"
            if item.poster <> invalid and item.poster <> "" then
                art = item.poster
            else if m.mode = "episodes" and m.selectedShow <> invalid then
                if m.selectedShow.poster <> invalid and m.selectedShow.poster <> "" then
                    art = m.selectedShow.poster
                end if
            end if
            m.tilePosters[i].uri = art
            m.tileTitles[i].text = item.title
            isSelected = index = m.selectedIndex
            m.tileFocuses[i].visible = isSelected
            if isSelected then
                m.tileTitles[i].color = "0xFFFFFFFF"
            else
                m.tileTitles[i].color = "0xAAC0CCFF"
            end if
        end if
    end for
end sub

sub onFocused()
    if m.items.count() = 0 then return
    item = m.items[m.selectedIndex]
    info = item
    if m.mode = "episodes" and m.selectedShow <> invalid then info = m.selectedShow
    if info.poster <> invalid and info.poster <> "" then
        m.heroPoster.uri = info.poster
    else
        m.heroPoster.uri = "pkg:/images/tile-fhd.png"
    end if
    m.heroTitle.text = info.title
    details = ""
    if info.category <> invalid then details = info.category
    if info.year <> invalid and info.year <> "" then details = details + "  " + info.year
    if info.genre <> invalid and info.genre <> "" then details = details + "  " + info.genre
    if info.channel <> invalid then details = info.channel + "  LIVE"
    m.heroMeta.text = details
    if info.description <> invalid then
        m.heroDescription.text = info.description
    else
        m.heroDescription.text = ""
    end if
end sub

sub moveSelection(delta as Integer)
    if m.items.count() = 0 then return
    nextIndex = m.selectedIndex + delta
    if nextIndex < 0 then nextIndex = 0
    if nextIndex >= m.items.count() then nextIndex = m.items.count() - 1
    if nextIndex = m.selectedIndex then return
    m.selectedIndex = nextIndex
    renderTiles()
    onFocused()
end sub

sub onSelect()
    if m.items.count() = 0 then return
    item = m.items[m.selectedIndex]
    if item.kind = "photo_album" then
        m.photoAlbumId = item.id
        m.photoIndex = 0
        postUrl(m.base + "/photos/select?id=" + item.id, "photo_selected")
        return
    end if
    if item.kind = "recent" then
        m.beforeEpisodes = m.items
        m.beforeEpisodesIndex = m.selectedIndex
        m.beforeEpisodesMode = m.mode
        m.selectedShow = {title:m.lastTitle, show:m.lastShow}
        loadUrl(m.base + "/episodes?show=" + m.lastShow, "history_episodes")
        return
    end if
    if item.kind = "show" then
        m.beforeEpisodes = m.items
        m.beforeEpisodesIndex = m.selectedIndex
        m.beforeEpisodesMode = m.mode
        m.selectedShow = item
        m.showTitle = item.title
        target = m.base + "/episodes?show=" + item.show
        if item.lastKey <> invalid and item.lastKey <> "" then
            target = target + "&last=" + item.lastKey
        end if
        loadUrl(target, "episodes")
        return
    end if
    if item.url <> invalid and item.url <> "" then
        startPlayback(item)
        return
    end if
    if item.id <> invalid then
        playEpisode(item)
        return
    end if
    m.message.text = "当前项目暂无播放地址"
end sub

sub rememberEpisode()
    if not validIyfKey(m.currentShow) or not validIyfKey(m.currentEpisode) then return
    m.lastShow = m.currentShow
    m.lastEpisode = m.currentEpisode
    if m.showTitle = invalid or m.showTitle = "" then m.showTitle = m.playTitle
    m.lastTitle = m.showTitle
    m.history.Write("show", m.lastShow)
    m.history.Write("episode", m.lastEpisode)
    m.history.Write("title", m.lastTitle)
    m.history.Flush()
end sub

sub playEpisode(item as Object)
    m.currentShow = item.show
    m.currentEpisode = item.id
    m.playTitle = item.title
    if m.selectedShow <> invalid and m.selectedShow.show = item.show then
        m.showTitle = m.selectedShow.title
    else if m.lastShow = item.show and m.lastTitle <> invalid and m.lastTitle <> "" then
        m.showTitle = m.lastTitle
    end if
    loadUrl(m.base + "/play?show=" + item.show + "&id=" + item.id, "play")
end sub

sub showPlayerStatus(status as String)
    m.seekNotice.text = status
    m.playerBanner.visible = true
    m.playerBannerTimer.control = "stop"
    m.playerBannerTimer.control = "start"
end sub

sub navigateEpisode(direction as Integer)
    if not validIyfKey(m.currentShow) then
        showPlayerStatus("无法切集：缺少当前剧集信息")
        return
    end if
    if direction < 0 then
        showPlayerStatus("已收到 ↑ · 正在查找上一集...")
    else
        showPlayerStatus("已收到 ↓ · 正在查找下一集...")
    end if
    m.episodeDirection = direction
    loadUrl(m.base + "/episodes?show=" + m.currentShow, "navigate_episodes")
end sub

sub startPlayback(item as Object)
    media = CreateObject("roSGNode", "ContentNode")
    media.url = item.url
    urlPath = LCase(item.url)
    queryStart = Instr(1, urlPath, "?")
    if queryStart > 0 then urlPath = Left(urlPath, queryStart - 1)
    media.streamformat = "hls"
    if Right(urlPath, 4) = ".mp4" then media.streamformat = "mp4"
    ' Roku OS native playback UI uses a system font without Chinese glyphs.
    ' Do not send a CJK title to its built-in header; display the title
    ' using our packaged Noto Sans CJK font in the custom overlay instead.
    media.title = " "
    m.playerTitle.text = item.title
    m.seekNotice.text = "正在加载：" + item.title
    m.seekProgressTimer.control = "stop"
    m.seekProgress.visible = false
    m.seekTargetSeconds = invalid
    m.seekIsPending = false
    m.isLivePlayback = item.kind <> invalid and item.kind = "live"
    media.live = m.isLivePlayback
    m.playerBanner.visible = true
    m.playerBannerTimer.control = "stop"
    if item.headers <> invalid then
        headers = []
        if item.headers.Referer <> invalid then headers.push("Referer: " + item.headers.Referer)
        if item.headers["User-Agent"] <> invalid then headers.push("User-Agent: " + item.headers["User-Agent"])
        if headers.count() > 0 then media.HttpHeaders = headers
    end if
    m.video.seekMode = "accurate"
    m.video.content = media
    m.video.visible = true
    m.video.control = "play"
    rememberEpisode()
    m.top.setFocus(true)
end sub

sub onVideoState()
    currentState = m.video.state
    print "NEO_VIDEO_STATE "; currentState
    if currentState = "playing" then
        showPlayerStatus("正在播放：" + m.playerTitle.text)
    else if currentState = "paused" then
        m.playerBannerTimer.control = "stop"
        m.playerBanner.visible = true
        m.seekNotice.text = "已暂停 · 按 OK 或播放键继续"
    end if
    if currentState = "error" then
        m.playerBannerTimer.control = "stop"
        m.playerBanner.visible = false
        m.seekProgressTimer.control = "stop"
        m.seekProgress.visible = false
        m.seekIsPending = false
        print "NEO_VIDEO_ERROR "; m.video.errorCode; " "; m.video.errorMsg
        m.message.text = "视频暂时不可用，按 Back 返回"
        m.video.control = "stop"
        m.video.visible = false
        m.top.setFocus(true)
    end if
end sub

sub onPlayerBannerTimeout()
    m.playerBanner.visible = false
    m.seekNotice.text = ""
end sub

function formatSeekTime(value as Dynamic) as String
    if value = invalid or value < 0 then return "--:--"
    whole = Int(value)
    hours = Int(whole / 3600)
    minutes = Int((whole - hours * 3600) / 60)
    seconds = whole - hours * 3600 - minutes * 60
    mm = Right("0" + Str(minutes).Trim(), 2)
    ss = Right("0" + Str(seconds).Trim(), 2)
    if hours > 0 then
        return Str(hours).Trim() + ":" + mm + ":" + ss
    end if
    return mm + ":" + ss
end function

sub updateSeekProgress(atPosition as Dynamic)
    total = m.video.duration
    if atPosition = invalid or atPosition < 0 then atPosition = 0
    if total = invalid or total <= 0 then
        m.seekFill.width = 0
        m.seekTimes.text = formatSeekTime(atPosition) + " / --:--"
    else
        if atPosition > total then atPosition = total
        fraction = atPosition / total
        fillWidth = Int(fraction * 1645)
        if fillWidth < 0 then fillWidth = 0
        if fillWidth > 1645 then fillWidth = 1645
        m.seekFill.width = fillWidth
        m.seekTimes.text = formatSeekTime(atPosition) + " / " + formatSeekTime(total)
    end if
end sub

sub onVideoPosition()
    if not m.seekProgress.visible or m.isLivePlayback then return
    currentSeconds = m.video.position
    if currentSeconds = invalid then return
    if m.seekIsPending and m.seekTargetSeconds <> invalid then
        if Abs(currentSeconds - m.seekTargetSeconds) > 6 then return
        m.seekIsPending = false
    end if
    updateSeekProgress(currentSeconds)
end sub

sub onSeekProgressTimeout()
    m.seekProgress.visible = false
    m.seekIsPending = false
end sub

sub seekRelative(offset as Integer)
    if m.isLivePlayback then
        m.seekNotice.text = "直播频道：不支持快进或快退"
        m.playerBanner.visible = true
        m.playerBannerTimer.control = "stop"
        m.playerBannerTimer.control = "start"
        return
    end if

    currentPosition = m.video.position
    totalDuration = m.video.duration
    if m.seekIsPending and m.seekTargetSeconds <> invalid then
        currentPosition = m.seekTargetSeconds
    end if
    if currentPosition = invalid or currentPosition < 0 then
        m.seekNotice.text = "播放尚未准备好，请稍后重试"
        m.playerBanner.visible = true
        m.playerBannerTimer.control = "stop"
        m.playerBannerTimer.control = "start"
        return
    end if

    target = currentPosition + offset
    if target < 0 then target = 0
    if totalDuration <> invalid and totalDuration > 2 then
        if target > totalDuration - 2 then target = totalDuration - 2
    end if
    m.seekTargetSeconds = target
    m.seekIsPending = true
    m.video.seek = target

    if offset > 0 then
        m.seekDirection.text = "快进 30 秒"
    else
        m.seekDirection.text = "快退 30 秒"
    end if
    m.seekNotice.text = ""
    updateSeekProgress(target)
    m.seekProgress.visible = true
    m.seekProgressTimer.control = "stop"
    m.seekProgressTimer.control = "start"
    print "NEO_SEEK requested "; target; " from "; currentPosition
end sub

sub onSearch()
    choice = m.dialog.buttonSelected
    if choice = 0 then
        query = m.dialog.text
        m.top.dialog = invalid
        if query = invalid or query = "" then
            showCategory(m.lastCategory)
            return
        end if
        m.selectedShow = invalid
        m.activeTab = 0
        updateTab()
        m.pending = "search"
        m.message.text = "搜索中..."
        m.request.control = "stop"
        m.request.response = ""
        m.request.search = query
        m.request.url = m.base + "/search"
        m.request.control = "run"
        m.top.setFocus(true)
    else
        m.top.dialog = invalid
        showCategory(m.lastCategory)
    end if
end sub

function photoMaskUri(index as Integer) as String
    ' Each photo receives a fresh random arrangement of varied-size circles.
    ' Masks are packaged locally so no image or circle layout is downloaded.
    randomPart = Rnd(20) - 1
    maskIndex = (index * 7 + randomPart) mod 20
    if maskIndex = m.lastCircleMask then maskIndex = (maskIndex + 1) mod 20
    m.lastCircleMask = maskIndex
    suffix = Str(maskIndex).Trim()
    if maskIndex < 10 then suffix = "0" + suffix
    return "pkg:/images/circle-masks/circles-" + suffix + ".png"
end function

sub configurePhotoMotion(slot as Integer, index as Integer)
    ' Set all transforms while the next masked layer is hidden. This prevents
    ' the old bug where a new photo briefly appears at the old image's scale.
    variant = index mod 6
    if variant = 0 then
        startScale = 1.0
        endScale = 1.07
        panA = [0, 0]
        panB = [-32, -18]
    else if variant = 1 then
        startScale = 1.07
        endScale = 1.0
        panA = [32, 16]
        panB = [0, 0]
    else if variant = 2 then
        startScale = 1.045
        endScale = 1.045
        panA = [-25, 0]
        panB = [25, 0]
    else if variant = 3 then
        startScale = 1.045
        endScale = 1.045
        panA = [25, 0]
        panB = [-25, 0]
    else if variant = 4 then
        startScale = 1.045
        endScale = 1.045
        panA = [0, -20]
        panB = [0, 20]
    else
        startScale = 1.045
        endScale = 1.045
        panA = [0, 20]
        panB = [0, -20]
    end if
    if slot = 0 then
        m.photoMotionA.control = "stop"
        m.photoPanA.keyValue = [panA, panB]
        m.photoZoomA.keyValue = [[startScale, startScale], [endScale, endScale]]
        m.photoImageA.translation = panA
        m.photoImageA.scale = [startScale, startScale]
    else
        m.photoMotionB.control = "stop"
        m.photoPanB.keyValue = [panA, panB]
        m.photoZoomB.keyValue = [[startScale, startScale], [endScale, endScale]]
        m.photoImageB.translation = panA
        m.photoImageB.scale = [startScale, startScale]
    end if
end sub

sub queuePhoto(index as Integer)
    if m.photoItems.count() = 0 then return
    if m.photoIncomingSlot <> -1 or m.photoTransitioning then return
    m.photoTimer.control = "stop"
    m.photoNextIndex = index
    item = m.photoItems[index]
    m.photoIncomingUri = item.image
    slot = 0
    if m.photoActiveSlot = 0 then slot = 1
    m.photoIncomingSlot = slot
    configurePhotoMotion(slot, index)
    uri = photoMaskUri(index)
    if slot = 0 then
        m.photoMaskA.visible = false
        m.photoMaskA.opacity = 0
        m.photoMaskA.maskUri = uri
        m.photoImageA.uri = item.image
    else
        m.photoMaskB.visible = false
        m.photoMaskB.opacity = 0
        m.photoMaskB.maskUri = uri
        m.photoImageB.uri = item.image
    end if
    if not m.photoViewer.visible then
        m.photoViewer.visible = true
        m.photoRefreshTimer.control = "start"
    end if
    m.photoViewerLabel.text = item.title
end sub

sub onPhotoImageLoadedA()
    onIncomingPhotoLoaded(0)
end sub

sub onPhotoImageLoadedB()
    onIncomingPhotoLoaded(1)
end sub

sub onIncomingPhotoLoaded(slot as Integer)
    if m.photoIncomingSlot <> slot or not m.photoViewer.visible then return
    image = m.photoImageA
    if slot = 1 then image = m.photoImageB
    if image.uri <> m.photoIncomingUri then return
    if image.loadStatus = "failed" then
        m.photoIncomingSlot = -1
        m.photoViewerLabel.visible = true
        m.photoViewerLabel.text = "照片加载失败，按 → 跳过"
        if m.photoActiveSlot <> -1 and not m.photoPaused then m.photoTimer.control = "start"
        return
    end if
    if image.loadStatus <> "ready" then return
    ' The bitmap is already decoded; reveal its prepared circular mask only
    ' through a crossfade. The outgoing masked layer continues to play.
    m.photoTransitioning = true
    m.photoIncomingSlot = -1
    m.photoTransition.control = "stop"
    if slot = 0 then
        m.photoMaskA.visible = true
        m.photoMaskA.opacity = 0
        m.photoFadeA.keyValue = [0, 1]
        m.photoFadeB.keyValue = [1, 0]
        m.photoMotionA.control = "start"
    else
        m.photoMaskB.visible = true
        m.photoMaskB.opacity = 0
        m.photoFadeA.keyValue = [1, 0]
        m.photoFadeB.keyValue = [0, 1]
        m.photoMotionB.control = "start"
    end if
    if m.photoActiveSlot = -1 then
        ' Fade the first image from black without revealing a naked Poster.
        if slot = 0 then m.photoMaskB.opacity = 0
        if slot = 1 then m.photoMaskA.opacity = 0
    end if
    m.photoTransition.control = "start"
    m.photoFadeTimer.control = "start"
end sub

sub onPhotoTransitionDone()
    if not m.photoTransitioning then return
    slot = 0
    if m.photoMaskB.opacity > m.photoMaskA.opacity then slot = 1
    m.photoTransition.control = "stop"
    if slot = 0 then
        m.photoMaskA.opacity = 1
        m.photoMaskB.opacity = 0
        m.photoMaskB.visible = false
        m.photoMotionB.control = "stop"
    else
        m.photoMaskB.opacity = 1
        m.photoMaskA.opacity = 0
        m.photoMaskA.visible = false
        m.photoMotionA.control = "stop"
    end if
    m.photoActiveSlot = slot
    m.photoIndex = m.photoNextIndex
    m.photoTransitioning = false
    if not m.photoPaused then m.photoTimer.control = "start"
end sub

sub fetchAlbumPhotos(reason as String)
    if m.photoPending <> "" then return
    m.photoPending = reason
    m.photoRequest.response = ""
    m.photoRequest.search = ""
    m.photoRequest.method = "GET"
    m.photoRequest.url = m.base + "/photos?album=" + m.photoAlbumId
    m.photoRequest.control = "run"
end sub

sub onPhotoResponse()
    if m.photoPending = "" then return
    response = m.photoRequest.response
    if response = invalid or response = "" then return
    m.photoPending = ""
    data = ParseJson(response)
    if data = invalid or data.error <> invalid then
        m.message.text = "照片加载失败，请重新选择相册"
        return
    end if
    m.photoItems = data.items
    if m.photoItems = invalid then m.photoItems = []
    if m.photoItems.count() > 0 then
        if m.photoIndex >= m.photoItems.count() then m.photoIndex = 0
        showCurrentPhoto()
        m.message.text = Str(m.photoItems.count()).Trim() + " 张照片"
    else
        closePhotos()
        m.message.text = "暂无缓存照片。请先在 iPhone 打开 Neo 并授权照片"
    end if
end sub

sub showCurrentPhoto()
    if m.photoItems.count() = 0 then return
    item = m.photoItems[m.photoIndex]
    if m.photoActiveSlot = 0 and m.photoImageA.uri = item.image then return
    if m.photoActiveSlot = 1 and m.photoImageB.uri = item.image then return
    queuePhoto(m.photoIndex)
end sub

sub closePhotos()
    m.photoTimer.control = "stop"
    m.photoRefreshTimer.control = "stop"
    m.photoFadeTimer.control = "stop"
    m.photoTransition.control = "stop"
    m.photoMotionA.control = "stop"
    m.photoMotionB.control = "stop"
    m.photoViewer.visible = false
    m.photoMaskA.visible = false
    m.photoMaskB.visible = false
    m.photoMaskA.opacity = 0
    m.photoMaskB.opacity = 0
    m.photoImageA.uri = ""
    m.photoImageB.uri = ""
    m.photoViewerLabel.visible = false
    m.photoActiveSlot = -1
    m.photoIncomingSlot = -1
    m.photoIncomingUri = ""
    m.photoTransitioning = false
    m.photoPaused = false
end sub

sub advancePhoto(delta as Integer)
    if m.photoItems.count() = 0 then return
    if m.photoIncomingSlot <> -1 or m.photoTransitioning then return
    index = (m.photoIndex + delta + m.photoItems.count()) mod m.photoItems.count()
    queuePhoto(index)
end sub

sub onPhotoTimer()
    if m.photoViewer.visible and not m.photoPaused then advancePhoto(1)
end sub

sub onPhotoRefresh()
    if m.photoViewer.visible and m.photoPending = "" then
        fetchAlbumPhotos("refresh")
    end if
end sub

function onKeyEvent(key as String, press as Boolean) as Boolean
    if not press then return false
    if m.top.dialog <> invalid then return false
    if m.photoViewer.visible then
        if key = "back" then
            closePhotos()
            return true
        end if
        if key = "left" then
            advancePhoto(-1)
            return true
        end if
        if key = "right" then
            advancePhoto(1)
            return true
        end if
        if key = "OK" or key = "play" or key = "pause" then
            m.photoPaused = not m.photoPaused
            if m.photoPaused then
                m.photoTimer.control = "stop"
                m.photoMotionA.control = "pause"
                m.photoMotionB.control = "pause"
            else
                if m.photoActiveSlot = 0 then m.photoMotionA.control = "resume"
                if m.photoActiveSlot = 1 then m.photoMotionB.control = "resume"
                if not m.photoTransitioning and m.photoIncomingSlot = -1 then m.photoTimer.control = "start"
            end if
            return true
        end if
        return true
    end if
    ' Up/Down navigate episodes. Roku reserves the * key for system options.
    if m.video.visible and (key = "up" or key = "down") then
        if key = "up" then
            navigateEpisode(-1)
        else
            navigateEpisode(1)
        end if
        return true
    end if
    if key = "back" and m.video.visible then
        m.playerBannerTimer.control = "stop"
        m.playerBanner.visible = false
        m.seekNotice.text = ""
        m.seekProgressTimer.control = "stop"
        m.seekProgress.visible = false
        m.seekIsPending = false
        m.video.control = "stop"
        m.video.visible = false
        m.top.setFocus(true)
        return true
    end if
    if key = "back" and m.mode = "episodes" then
        if m.beforeEpisodesMode = "search" then
            m.mode = "search"
            m.selectedShow = invalid
            displayItems(m.beforeEpisodes)
            m.selectedIndex = m.beforeEpisodesIndex
            renderTiles()
            onFocused()
        else
            showCategory(m.lastCategory)
            m.selectedIndex = m.beforeEpisodesIndex
            renderTiles()
            onFocused()
        end if
        return true
    end if
    if key = "back" and m.mode = "search" then
        showCategory(m.lastCategory)
        return true
    end if
    ' Handle the remote Play/Pause button ourselves; the Video node is not focused.
    ' Select/OK also toggles playback while the full-screen player is active.
    if m.video.visible and (key = "play" or key = "pause" or key = "OK") then
        showPlayerStatus("已收到播放/暂停键 · 正在处理...")
        if m.video.state = "paused" then
            m.video.control = "resume"
            m.seekNotice.text = "继续播放"
            m.playerBannerTimer.control = "stop"
            m.playerBannerTimer.control = "start"
        else if m.video.state = "playing" then
            m.video.control = "pause"
            m.seekNotice.text = "已暂停 · 按 OK 或播放键继续"
            m.playerBannerTimer.control = "stop"
        end if
        m.playerBanner.visible = true
        return true
    end if
    if m.video.visible and (key = "left" or key = "right") then
        if key = "left" then
            seekRelative(-30)
        else
            seekRelative(30)
        end if
        return true
    end if
    if not m.video.visible then
        if key = "left" then
            switchCategory(-1)
            return true
        end if
        if key = "right" then
            switchCategory(1)
            return true
        end if
        if key = "up" then
            moveSelection(-1)
            return true
        end if
        if key = "down" then
            moveSelection(1)
            return true
        end if
        if key = "OK" then
            onSelect()
            return true
        end if
    end if
    return false
end function
