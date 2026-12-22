sub init()
    m.top.functionName = "fetch"
end sub
sub fetch()
    x = CreateObject("roUrlTransfer")
    requestUrl = m.top.url
    if m.top.search <> invalid and m.top.search <> "" then
        requestUrl = requestUrl + "?q=" + x.Escape(m.top.search)
    end if
    x.SetUrl(requestUrl)
    x.SetCertificatesFile("common:/certs/ca-bundle.crt")
    x.InitClientCertificates()
    x.AddHeader("Accept", "application/json")
    if m.top.method = "POST" then
        ' roUrlTransfer.PostFromString returns an Integer HTTP status code,
        ' not response text. Never compare its return value against "".
        code = x.PostFromString("{}")
        if code >= 200 and code < 300 then
            m.top.response = FormatJson({ok: true, status: code})
        else
            m.top.response = FormatJson({error: "请求失败 HTTP " + Str(code).Trim()})
        end if
        return
    end if
    body = x.GetToString()
    if body = invalid or body = "" then
        m.top.response = FormatJson({error: "网络请求失败，请稍后重试"})
    else
        m.top.response = body
    end if
end sub
