#!/bin/sh
# Public navigation only. No login, generation, uploads, signatures or submissions.
set -eu
command -v webhelm >/dev/null
command -v python3 >/dev/null
profile=${WEBHELM_PROFILE:?Set WEBHELM_PROFILE to an existing authorized browser profile}
probe() (
  name=$1; url=$2; expected_host=$3
  sid=$(webhelm --profile "$profile" session start --url "$url" | python3 -c 'import json,sys; print(json.load(sys.stdin)["session_id"])') || exit 2
  test -n "$sid" || exit 2
  trap 'webhelm --profile "$profile" session stop "$sid" >/dev/null 2>&1 || true' EXIT
  sleep 3
  printf '%s\n' "CHECK $name"
  webhelm --profile "$profile" session exec "$sid" <<'JS' | python3 -c 'import json,sys; r=json.load(sys.stdin); result=json.loads(r["stdout"]); result["status"]="reachable" if r.get("ok") and result.get("host")==sys.argv[1] and result.get("observed") else "blocked_or_unverified"; print(json.dumps(result,ensure_ascii=False)); sys.exit(0 if result["status"]=="reachable" else 2)' "$expected_host"
const p=await page_info(); const s=String(await snapshot()); const t=['开店证明','生成文件','登记办照','我要办企业','个人','登录','个体工商户','Seller','Sign up','入驻','东南亚']; console.log(JSON.stringify({host:p.url?.split('/')[2],title:p.title,state:p.readyState,observed:t.filter(x=>s.includes(x))}));
JS
)
status=0
probe taobao 'https://openshop.taobao.com/registrationstatement/index.htm#/' openshop.taobao.com || status=2
probe guangzhou 'https://scjgj.gz.gov.cn/ywt/' scjgj.gz.gov.cn || status=2
probe tiktok 'https://seller.tiktokshopglobalselling.com/account/register/sea' seller.tiktokshopglobalselling.com || status=2
exit "$status"
