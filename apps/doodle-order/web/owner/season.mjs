// First season: one character, one story, eight orders. Editable once created.
// owner_note stays on the owner's page.
const E = (title, brief, items, reward, owner_note) => ({ title, brief, items, reward, owner_note });
export const SEASON = {
  title: '第一季：它醒了',
  logline: '一个手绘角色从纸上醒来，一步步找到自己的家和朋友。',
  episodes: [
    E('主角诞生', '我们需要一个原创主角。人、动物、怪物都可以，风格完全由你定。', ['画一个全身正面的主角', '给它起名字，写一个小怪癖', '导出透明背景的 PNG', '导出缩时录屏'], 10, '形体和角色设计'),
    E('同一张脸，六种心情', '主角第一次有了情绪。只画头部就行。', ['画 6 个表情，至少有一个夸张的', '每个表情单独一张', '导出缩时录屏'], 12, '脸部结构和情绪'),
    E('它身后有什么？', '观众想看主角转身。背面可以藏一个小秘密。', ['画侧面', '画背面，藏一个小秘密', '三个角度的身高对齐', '导出缩时录屏'], 12, '立体感和一致性'),
    E('快跑！', '主角遇到了麻烦，必须动起来。', ['画 5 个动作，其中一个是奔跑', '每个动作单独一张', '导出缩时录屏'], 15, '人体和动态'),
    E('它住在哪里？', '画出主角的房间。房间要让人猜到它的性格。', ['画出地面和两面墙', '放 5 件能说明性格的东西', '把主角放进去', '导出缩时录屏'], 15, '透视和构图'),
    E('天黑了', '同一个房间，到了晚上，有什么不一样？', ['复制上一集的房间', '选一个光源，改成夜晚', '加一个只在晚上出现的东西', '导出缩时录屏'], 12, '光影和色彩'),
    E('新朋友', '夜里来了一位新朋友。用 4 格讲完它们怎么认识的。', ['设计一个新角色', '画 4 格草稿', '完成 4 格漫画', '导出缩时录屏'], 15, '叙事和分镜'),
    E('全家福', '第一季结局：把大家做成一套贴纸。', ['选 8 个最喜欢的角色或表情', '每张加白色边框', '排成一张贴纸页', '导出缩时录屏'], 15, '完成度和成品意识'),
  ],
};
export function withDates(season, firstDue) {
  const start = Date.parse(firstDue + 'T00:00:00Z');
  if (!Number.isFinite(start)) throw Error('先选第一集的交稿日');
  return { ...season, episodes: season.episodes.map((e, i) => ({ ...e, due: new Date(start + i * 7 * 864e5).toISOString().slice(0, 10) })) };
}
