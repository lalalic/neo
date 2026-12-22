sub Main(args as Dynamic)
    screen = CreateObject("roSGScreen")
    port = CreateObject("roMessagePort")
    screen.SetMessagePort(port)

    ' Receives ECP /input when Neo is already running.
    networkInput = CreateObject("roInput")
    networkInput.SetMessagePort(port)
    scene = screen.CreateScene("MainScene")
    applyAgentDeepLink(scene, args)
    screen.Show()

    while true
        msg = Wait(0, port)
        if type(msg) = "roSGScreenEvent" then
            if msg.IsScreenClosed() then exit while
        else if type(msg) = "roInputEvent" then
            if msg.IsInput() then applyAgentDeepLink(scene, msg.GetInfo())
        end if
    end while
end sub

sub applyAgentDeepLink(scene as Object, data as Dynamic)
    if data = invalid then return
    if type(data) <> "roAssociativeArray" then return
    content = data.contentid
    kind = data.mediatype
    if content = invalid or kind = invalid then return
    if type(content) <> "roString" and type(content) <> "String" then return
    if type(kind) <> "roString" and type(kind) <> "String" then return
    kind = LCase(kind)
    if kind <> "movie" and kind <> "episode" and kind <> "series" then return
    if data.title <> invalid then scene.externalTitle = data.title
    scene.externalContentId = content
    print "NEO_AGENT_DEEP_LINK received"; " "; kind
end sub
