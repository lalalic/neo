// UI copy only. Never translate user text, worker reports, titles or filenames.
const neoAgentsZh={
 'Sign in to Neos':'登录 Neos','THIS MAC ONLY':'仅限这台 Mac','PRIVATE · SHORT SESSION':'私密 · 短时会话',
 'Owner access key':'所有者访问密钥','Six-digit Neo code':'六位 Neo 验证码','Unlock workspace':'解锁工作区','Sign out':'退出登录',
 'Archived chats':'已归档聊天','Clear agent':'清除智能体','Cancel':'取消','Delete permanently':'永久删除',
 'Conversation':'对话','Choose a seat':'选择一个席位','Reports, questions and your answers remain in this private transcript. The agent can ask another question until you close its seat or its live connection times out.':'报告、问题和回答保存在此私密对话中。你关闭席位或连接中断前，智能体可以继续提问。',
 'Transcript':'对话记录','Pending directions':'待发送指示','Continue with directions':'按指示继续',
 'Conversation changed. Review your draft before sending it in this mode.':'对话状态已变更。请检查草稿后再发送。',
 'Use this mode':'使用当前模式','Pending attachments':'待发送附件','Add attachments':'添加附件',
 'Queue as direction':'加入待发送指示','Send direction':'发送指示','Send answer':'发送回答',
 'Answer neo':'回复 Neo','Working, steer neo':'正在工作，指导 Neo','Neo unavailable':'Neo 暂不可用','Choose an agent':'选择智能体',
 'Starting':'正在启动','Working':'正在处理','Reconnecting worker':'正在重新连接','Waiting for your answer':'等待你的回答',
 'Worker disconnected':'智能体已断开','Clearing · waiting for Dot':'正在清除 · 等待 Dot','Replacing worker':'正在替换智能体',
 'Timed out':'已超时','Stopped':'已停止','Archived · read-only':'已归档 · 只读',
 'Sending…':'正在发送…','Saved · waiting for the agent':'已保存 · 等待智能体','Delivered · waiting for the agent to start':'已送达 · 等待智能体开始',
 'Agent is working':'智能体正在处理','Saved · worker not connected':'已保存 · 智能体未连接','Couldn’t confirm delivery':'无法确认送达',
 'Just now':'刚刚','Yesterday, {time}':'昨天 {time}','Finishing':'收尾中','Chat':'聊天',
 'Change {title} from API to Chat':'将 {title} 从 API 切换到聊天','Change {title} from Chat to API':'将 {title} 从聊天切换到 API',
 'Switch to Chat; current API work finishes first':'切换到聊天（先完成当前 API 请求）',
 'Switch to API; chat history stays here':'切换到 API（保留聊天记录）','Clear {title}':'清除 {title}',
 'Clear {title}? The chat will be archived, not deleted, and the seat will be freed once the agent stops safely.':'清除 {title}？对话会归档而非删除；智能体安全停止后将释放席位。',
 'Clear this agent? The chat will be archived, not deleted, and the seat will be freed once the agent stops safely.':'清除该智能体？对话会归档而非删除；智能体安全停止后将释放席位。',
 'Delete archived chat {title}':'删除归档聊天 {title}',
 'Permanently delete “{title}”? This removes the transcript and its stored attachments from Neos.':'永久删除“{title}”？这会移除聊天记录和已保存的附件。',
 'Waiting for API worker':'等待 API 智能体','Ready for API requests':'可以接收 API 请求','Processing API request':'正在处理 API 请求','Stopping API request':'正在停止 API 请求','API worker':'API 智能体','API request failed':'API 请求失败','API request cancelled':'API 请求已取消',
 'Send a prompt to {model}':'向 {model} 发送提示词','Send API prompt':'发送 API 提示词',
 'API pool unavailable':'API 智能体池不可用','Queued for an API agent':'已排队，等待 API 智能体',
 'API agent is working':'API 智能体正在处理','API response complete':'API 请求已完成','API response needs more information':'API 结果需要更多信息',
 'Served by Agent {slot}':'由智能体 {slot} 处理','No Dots API worker online':'没有在线的 Dots API 智能体',
 'Dots queue or daily history capacity reached':'Dots 队列或今日记录已达上限',
 'Dots accepts 1–16000 bytes of user text':'Dots 接受 1–16000 字节的文本',
 ' · switching to Chat after the request':' · 请求完成后切回聊天','You':'你','You · Direction':'你 · 指示','Attachments: {files}':'附件：{files}',
 'Sent':'已发送','Already committed or delivered':'已提交或送达','Delete pending direction':'删除待发送指示','Remove':'移除',
 'Choose up to 3 non-empty files, 5 MiB each and 10 MiB total.':'最多 3 个非空文件；单个不超过 5 MiB，总共不超过 10 MiB。',
 'Draft changed. Review it before sending.':'草稿已变更，请检查后再发送。',
 'This agent changed; choose its current row.':'智能体已变更，请重新选择。',
 'This archive changed; choose it again.':'归档已变更，请重新选择。',
 'Directions or question changed; refresh before continuing':'指示或问题已变更，请刷新后继续。',
 'Composer changed; review the current question before sending':'对话状态已变更，请检查当前问题后再发送。',
 'Direction already committed; send a correction instead':'指示已提交，请发送一条更正。',
 'Installed skills':'已安装的 Skill','Show 20 earlier messages':'显示前 20 条消息','Request failed':'请求失败。','Owner sign-in required':'请先以所有者身份登录。','Sign in again':'请重新登录。','Sign-in failed':'登录失败。'
};
function pageFragment(){
 const params=new URLSearchParams(location.hash.slice(1,64));
 const lang=params.get('lang'),raw=params.get('seat')??'';
 const n=/^[1-9][0-9]{0,3}$/.test(raw)?Number(raw):0;
 const slot=(n>=1&&n<=40)||(n>=1001&&n<=1040)?n:null;
 return {lang:['en','zh'].includes(lang)?lang:null,slot};
}
let neoAgentsLang=pageFragment().lang||'zh';
function words(key,values={}){
 if(typeof key!=='string')key='Request failed';
 return (neoAgentsLang==='zh'?Object.hasOwn(neoAgentsZh,key)?neoAgentsZh[key]:key:key)
  .replace(/\{([a-z]+)\}/g,(whole,name)=>Object.hasOwn(values,name)?String(values[name]):whole);
}
const copyNodes=new WeakMap();
function paintLocale(lang){
 neoAgentsLang=lang;
 document.documentElement.lang=lang==='zh'?'zh-CN':'en';
 document.querySelectorAll('[data-copy],[data-copy-aria],[data-copy-title]').forEach(el=>{
  if(!copyNodes.has(el))copyNodes.set(el,{text:el.textContent,aria:el.getAttribute('aria-label'),title:el.getAttribute('title')});
  const base=copyNodes.get(el);
  if(el.hasAttribute('data-copy'))el.textContent=words(base.text);
  if(base.aria&&el.hasAttribute('data-copy-aria'))el.setAttribute('aria-label',words(base.aria));
  if(base.title&&el.hasAttribute('data-copy-title'))el.title=words(base.title);
 });
 document.querySelectorAll('[data-language-toggle]').forEach(b=>b.setAttribute('aria-checked',String(lang==='zh')));
}
