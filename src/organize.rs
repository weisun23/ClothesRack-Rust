//! 可选的分流、临时挂件、场景切换与演示保护。只记录功能状态和数量，日志不含规则和应用名称。
use super::*;
use model::Temporary;

pub(super) fn expand_template(value: &str) -> String {
    if !value.contains("{{") {
        return value.to_owned();
    }
    let at = now();
    let d = local_time(at);
    let time = format!("{:02}:{:02}:{:02}", d.wHour, d.wMinute, d.wSecond);
    let day = date(at);
    let weekday = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][d.wDayOfWeek as usize];
    value
        .replace("{{日期}}", &day)
        .replace("{{date}}", &day)
        .replace("{{时间}}", &time)
        .replace("{{time}}", &time)
        .replace("{{星期}}", weekday)
        .replace("{{年}}", &d.wYear.to_string())
        .replace("{{月}}", &format!("{:02}", d.wMonth))
        .replace("{{日}}", &format!("{:02}", d.wDay))
}

/// 常用模板只在明确调用时征询变量。取消保留当前连续粘贴队列，不读写系统剪贴板。
fn fill_template(value: &str, counter: &mut Option<u64>, last: u64) -> io::Result<Option<String>> {
    let text = expand_template(value);
    if !text.contains("{{") {
        return Ok(Some(text));
    }
    let pattern = regex::Regex::new(r"\{\{\s*([^{}\r\n]{1,36}?)\s*\}\}").unwrap();
    let mut fields = std::collections::HashMap::new();
    let mut output = String::new();
    let mut pos = 0;
    for cap in pattern.captures_iter(&text) {
        let whole = cap.get(0).unwrap();
        let key = cap[1].trim();
        if !fields.contains_key(key) {
            if fields.len() >= 12 {
                return Err(io::Error::other("超过 12 个变量，请使用工具箱里的文字模板"));
            }
            let v = match key {
                "剪贴板" | "clipboard" => {
                    if !confirm("本次模板将插入剪贴板文字，确认继续？") {
                        return Ok(None);
                    }
                    let Some(Clip::Text(value)) = read_clip(false, false, true) else {
                        return Err(io::Error::other("剪贴板中没有可用的文字"));
                    };
                    value
                }
                "编号" | "序号" | "counter" => {
                    let n = last.checked_add(1).ok_or_else(|| io::Error::other("编号已达上限，请重置"))?;
                    *counter = Some(n);
                    format!("{n:03}")
                }
                _ => {
                    let Some(v) = input(&format!("填写模板变量 · {key}"), "", false) else { return Ok(None) };
                    v
                }
            };
            fields.insert(key.to_owned(), v);
        }
        output.push_str(&text[pos..whole.start()]);
        output.push_str(&fields[key]);
        if output.len() > 1_000_000 {
            return Err(io::Error::other("模板填充结果过长"));
        }
        pos = whole.end()
    }
    output.push_str(&text[pos..]);
    if output.len() > 1_000_000 {
        return Err(io::Error::other("模板填充结果过长"));
    }
    Ok(Some(output))
}
/// 按本地日历找下一个日期边界，跨夏令时时不固定假设当天有 24 小时。
fn midnight(at: u64) -> u64 {
    let today = date(at);
    let (mut low, mut high) = (at, at + 27 * 3600000);
    while low + 1 < high {
        let mid = low + (high - low) / 2;
        if date(mid) == today {
            low = mid
        } else {
            high = mid
        }
    }
    high
}

impl App {
    /// 只有用户主动调用常用文字或连续粘贴时展开变量。写入成功后再递增每条模板自己的编号。
    pub(super) fn copy_template(&mut self, id: &str) -> io::Result<Option<bool>> {
        let Some(n) = self.s.texts.iter_mut().find(|v| v.id == id) else { return Ok(None) };
        let mut count = None;
        let Some(body) = fill_template(&n.content, &mut count, n.template_number.unwrap_or_default())? else {
            return Ok(None);
        };
        let ok = copy_text(self.h, &body);
        if let Some(next) = count.filter(|_| ok) {
            n.template_number = Some(next);
            self.save()?;
            records::log(&self.root, "模板编号已更新");
        }
        Ok(Some(ok))
    }
    pub(super) fn sample_template(&mut self) -> io::Result<()> {
        let samples = [
            ("每日工作记录", "{{日期}}  {{星期}}\n已完成：{{进展}}\n下一步：{{计划}}"),
            ("问题跟进", "问题 #{{编号}} · {{日期}}\n现象：{{剪贴板}}\n负责人：{{负责人}}"),
            ("常用回复", "{{称呼}}，已收到，我会在{{时间点}}前答复。"),
            ("Markdown 任务", "- [ ] **{{任务}}** · {{日期}} · {{编号}}"),
            ("自定义模板", "{{日期}}  {{编号}}  {{填写内容}}"),
        ];
        let opts = samples.iter().enumerate().map(|(i, (name, _))| (i as u32 + 1, *name, false)).collect::<Vec<_>>();
        let Some(i) = popup(self.h, &opts).checked_sub(1) else { return Ok(()) };
        let (name, value) = samples[i as usize];
        let Some(value) = input("模板 · {{日期}} {{时间}} {{剪贴板}} {{编号}} {{任意变量}}", value, true)
        else {
            return Ok(());
        };
        let id = self.s.add_text(value).ok_or_else(|| io::Error::other("文字不能为空或过长"))?;
        if self.s.texts[0].title.is_empty() {
            self.s.texts[0].title = name.into();
        }
        self.s.favorites.insert(Item::Note(id));
        self.invalidate_undo();
        self.change()?;
        self.flash("已加入常用文字，可从托盘调用");
        Ok(())
    }
    /// 每类挂件独立排序。自定义后全量操作留在二级菜单，隐藏项总能恢复。
    pub(super) fn item_popup(&mut self, kind: usize, items: &[(u32, &str, bool)]) -> io::Result<u32> {
        let prefs = self.s.item_actions.get(&kind).cloned().unwrap_or_default();
        let root = unsafe { CreatePopupMenu() };
        if root.is_null() {
            return Err(io::Error::last_os_error());
        }
        let pinned = prefs
            .iter()
            .filter(|&&v| v > 0)
            .filter_map(|&n| items.iter().find(|t| t.0 == n as u32).copied())
            .collect::<Vec<_>>();
        if !pinned.is_empty() {
            append_commands(root, &pinned);
            append_commands(root, &[(0, "", false)]);
        }
        // 把取下同杆图片、整组操作收进子菜单，减少在小屏上滚动和误触。常用项始终留在顶端。
        let groups: &[(&str, &[u32])] = &[
            ("图片识别与导出", &[21, 22, 5]),
            ("文件与位置", &[6, 7, 15, 16]),
            ("叠放组", &[51, 52, 53, 43, 44]),
            ("批量取下", &[11, 12, 13, 14]),
        ];
        let mut shown = false;
        let mut separator = false;
        for &row in items {
            if row.0 == 0 {
                separator = shown;
                continue;
            }
            if prefs.iter().any(|k| k.unsigned_abs() == row.0) {
                continue;
            }
            if let Some((name, ids)) = groups.iter().find(|(_, ids)| ids.contains(&row.0)) {
                let list = items
                    .iter()
                    .copied()
                    .filter(|t| ids.contains(&t.0) && !prefs.iter().any(|k| k.unsigned_abs() == t.0))
                    .collect::<Vec<_>>();
                if list.first().is_none_or(|v| v.0 != row.0) {
                    continue;
                }
                if list.len() > 1 {
                    append_group(root, name, &list)?;
                    shown = true;
                    continue;
                }
            }
            if separator {
                append_commands(root, &[(0, "", false)]);
                separator = false;
            }
            append_commands(root, &[row]);
            shown = true;
        }
        if shown {
            append_commands(root, &[(0, "", false)]);
        }
        if !prefs.is_empty() {
            append_group(root, "全部操作", items)?;
        }
        append_commands(root, &[(99, "自定义常用操作…", false)]);
        let pick = show_menu(self.h, root);
        if pick != 99 {
            return Ok(pick);
        }
        let mut rows = items
            .iter()
            .copied()
            .filter(|it| it.0 != 0)
            .map(|(k, n, _)| (k, n, prefs.contains(&(k as i32))))
            .collect::<Vec<_>>();
        rows.extend([(0, "", false), (101, "恢复默认排序", false)]);
        let n = popup(self.h, &rows);
        if n == 0 {
            return Ok(0);
        }
        if n == 101 {
            self.s.item_actions.remove(&kind);
        } else {
            let a = popup(
                self.h,
                &[
                    (1, "移到最前", false),
                    (2, "放到常用末尾", false),
                    (3, "仅在全部操作中显示", prefs.contains(&-(n as i32))),
                    (4, "恢复默认位置", false),
                ],
            );
            if a == 0 {
                return Ok(0);
            }
            let order = self.s.item_actions.entry(kind).or_default();
            order.retain(|k| k.unsigned_abs() != n);
            match a {
                1 => order.insert(0, n as i32),
                2 => order.push(n as i32),
                3 => order.push(-(n as i32)),
                _ => (),
            }
            if order.is_empty() {
                self.s.item_actions.remove(&kind);
            }
        }
        self.change()?;
        records::log(&self.root, &format!("常用操作 类型={kind}"));
        Ok(0)
    }

    /// 历史来自已有会话快照。比较相邻状态显示影响范围，不把文件名和正文写入日志。
    pub(super) fn refresh_history(&mut self) {
        if self.ui.page != Page::Activity {
            return;
        }
        let mut lines = Vec::new();
        let mut after = &self.s;
        for before in self.undo.iter().rev() {
            let mut removed = 0;
            let mut moved = 0;
            let mut added = 0;
            let mut from = None;
            let mut to = None;
            for (row, r) in before.rack().rods.iter().enumerate() {
                for item in &r.items {
                    match after.rack().locate(item) {
                        None => {
                            removed += 1;
                            from = Some(&r.name);
                        }
                        Some((n, _)) if n != row => {
                            moved += 1;
                            from = Some(&r.name);
                            to = Some(&after.rack().rods[n].name);
                        }
                        _ => (),
                    }
                }
            }
            for r in &after.rack().rods {
                added += r.items.iter().filter(|it| before.rack().locate(it).is_none()).count();
            }
            let lost =
                (before.images.len() + before.texts.len()).saturating_sub(after.images.len() + after.texts.len());
            let brief = |v: Option<&String>| v.map(|n| n.chars().take(14).collect::<String>()).unwrap_or_default();
            let label = if lost > 0 {
                format!("移除 {lost} 条记录 · 取下 {removed} 件")
            } else if moved > 0 {
                format!("{} → {} · 移动 {moved} 件", brief(from), brief(to))
            } else if removed > 0 {
                format!("{} · 取下 {removed} 件", brief(from))
            } else if added > 0 {
                format!("挂上 {added} 件")
            } else if before.annotations != after.annotations {
                "修改附注或标记".into()
            } else if before.rack().bundles != after.rack().bundles || before.rack().covers != after.rack().covers {
                "分组与封面".into()
            } else if before.labels != after.labels || before.tags != after.tags {
                "名称和标签".into()
            } else if before.favorites != after.favorites {
                "更新收藏".into()
            } else if before.texts != after.texts {
                "整理文字记录".into()
            } else {
                "调整顺序或挂架布局".into()
            };
            lines.push(label);
            after = before;
        }
        self.ui.history = lines;
        self.ui.can_redo = !self.redo.is_empty();
    }

    /// 会话摘要不入库。成功完成的处理目录可点击定位，不记录用户的正文和密钥。
    pub(super) fn log_activity(&mut self, title: String, dir: Option<PathBuf>) {
        if self.s.focused() {
            return;
        }
        self.ui.completed.push_front((format!("{}   ·   {title}", local_stamp(now())), dir));
        self.ui.completed.truncate(24);
    }

    pub(super) fn activity_action(&mut self, n: usize) -> io::Result<()> {
        match n {
            0 => return self.open(Page::Activity),
            1..=12 if n <= self.undo.len() && self.recycling.is_none() => {
                if n == 1 || confirm(&format!("撤销从这一步到现在的 {n} 次整理？可按 Ctrl+Y 逐步重做。"))
                {
                    for _ in 0..n {
                        self.restore_edit(false)?;
                    }
                }
            }
            20 => self.ui.index = self.ui.index.saturating_sub(1),
            21 => self.ui.index += 1,
            22 => self.ui.completed.clear(),
            23 => {
                shell("shell:RecycleBinFolder", None);
            }
            100..=123 => {
                if let Some((_, Some(path))) = self.ui.completed.get(n - 100) {
                    if !path.is_dir() || !shell(&path.to_string_lossy(), None) {
                        self.flash("输出文件夹已移走")
                    }
                }
            }
            _ => (),
        }
        self.paint()
    }

    /// 只更新关联信息，复制和导出的图片像素、网址和原文件保持原样。
    pub(super) fn annotate(&mut self, it: &Item, action: Act) -> io::Result<()> {
        if matches!(it, Item::Note(_)) || self.s.presenting {
            return Ok(());
        }
        let mut next = self.s.annotations.get(it.path()).cloned().unwrap_or_default();
        match action {
            Act::Annotate => {
                let Some(value) = input("附加便签 · 保存后可搜索，留空清除正文", &next.text, true)
                else {
                    return Ok(());
                };
                if value.len() > 64000 {
                    return Err(io::Error::other("附注最多 64 KB"));
                }
                next.text = value.trim().to_owned();
            }
            Act::Flag => {
                let pick = popup(
                    self.h,
                    &[
                        (1, "待处理", next.mark == 1),
                        (2, "重要", next.mark == 2),
                        (3, "稍后查看", next.mark == 3),
                        (4, "已处理", next.mark == 4),
                        (5, "清除标记", next.mark == 0),
                        (0, "", false),
                        (6, "加入叠放组…", false),
                        (7, "添加附注…", !next.text.is_empty()),
                        (8, "设置提醒…", next.alarm > 0),
                    ],
                );
                match pick {
                    1..=4 => next.mark = pick as u8,
                    5 => next.mark = 0,
                    6 => return self.join_bundle(it),
                    7 => return self.annotate(it, Act::Annotate),
                    8 => return self.annotate(it, Act::Alarm),
                    _ => return Ok(()),
                }
            }
            Act::Alarm => {
                let Some(time) = crate::sticky::pick_alarm(self.h, next.alarm)? else { return Ok(()) };
                next.alarm = time;
                if time != 0 && next.mark == 0 {
                    next.mark = 3
                }
            }
            _ => return Ok(()),
        }
        if next == self.s.annotations.get(it.path()).cloned().unwrap_or_default() {
            return Ok(());
        }
        let active = next.active();
        self.remember(self.s.clone());
        if active {
            self.s.annotations.insert(it.path().into(), next);
        } else {
            self.s.annotations.remove(it.path());
        }
        self.note_due = self.s.annotations.values().map(|v| v.alarm).filter(|v| *v > now()).min().unwrap_or_default();
        self.stop_hover();
        self.ui.remember_selection();
        self.change()?;
        records::log(&self.root, &format!("挂件附注 更新={action:?} 有标记={active}"));
        self.flash(if active { "已保存 · 搜索全部可查找附注" } else { "已清除附注" });
        Ok(())
    }

    /// 从截图卡片或右键菜单追加到现有组，先检查容量，跨杆时保留原组成员。
    fn join_bundle(&mut self, it: &Item) -> io::Result<()> {
        let scene = self.s.rack();
        let names = scene
            .bundles
            .iter()
            .map(|members| {
                let title = scene
                    .cover(members)
                    .map(|v| v.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| members[0].label(&self.s));
                format!(
                    "{} · {} 项",
                    title.lines().next().unwrap_or_default().chars().take(32).collect::<String>(),
                    members.len()
                )
            })
            .collect::<Vec<_>>();
        if names.is_empty() {
            self.flash("先多选两件挂件，按 Ctrl+G 叠放");
            return Ok(());
        }
        let menu = names
            .iter()
            .enumerate()
            .map(|(i, n)| (i as u32 + 1, n.as_str(), scene.bundles[i].contains(it)))
            .collect::<Vec<_>>();
        let Some(idx) = content_menu(self.h, &menu).checked_sub(1).map(|id| id as usize) else { return Ok(()) };
        if scene.bundles[idx].contains(it) {
            return Ok(());
        }
        let Some((row, last)) = scene.locate(scene.bundles[idx].last().unwrap()) else { return Ok(()) };
        let slot = last + 1 - usize::from(scene.locate(it).is_some_and(|(r, i)| r == row && i <= last));
        let old = self.s.clone();
        let rack = self.s.rack_mut();
        if !rack.place(it.clone(), row, slot) {
            self.flash("目标杆已满");
            return Ok(());
        }
        rack.separate_members(std::slice::from_ref(it));
        rack.bundles[idx].push(it.clone());
        rack.rods[row].collapsed = false;
        self.ui.row = row;
        self.remember(old);
        self.change()?;
        records::log(&self.root, &format!("加入叠放 目标杆={row}"));
        Ok(())
    }

    /// 封面永远用真实第一项，确保点封面或拖走它时操作的是看见的内容。
    pub(super) fn bundle_style(&mut self, it: &Item, cmd: u32) -> io::Result<()> {
        let scene = self.s.rack();
        let Some(group) = scene.bundles.iter().find(|m| m.contains(it)) else { return Ok(()) };
        let mut style = scene.cover(group).cloned().unwrap_or_else(|| model::BundleCover {
            item: group[0].clone(),
            name: String::new(),
            color: 0xff2358a0,
        });
        let old = self.s.clone();
        match cmd {
            51 => {
                let Some(title) = input("叠放组名称 · 最多 24 个字，留空清除", &style.name, false)
                else {
                    return Ok(());
                };
                if title.trim().chars().count() > 24 || title.trim().chars().any(char::is_control) {
                    return Err(io::Error::other("请输入最多 24 个可见字符"));
                }
                style.name = title.trim().into();
            }
            52 => {
                let colors = [
                    ("海蓝", 0xff2358a0),
                    ("松绿", 0xff127664),
                    ("赤红", 0xffac304b),
                    ("葡萄紫", 0xff6942a1),
                    ("琥珀", 0xff955111),
                    ("石墨", 0xff384455),
                ];
                let rows = colors
                    .iter()
                    .enumerate()
                    .map(|(i, (n, c))| (i as u32 + 1, *n, *c == style.color))
                    .collect::<Vec<_>>();
                let Some(i) = popup(self.h, &rows).checked_sub(1) else { return Ok(()) };
                style.color = colors[i as usize].1;
            }
            53 => {
                let labels = group
                    .iter()
                    .enumerate()
                    .map(|(i, it)| {
                        format!(
                            "{:02}  {}",
                            i + 1,
                            it.label(&self.s).lines().next().unwrap_or_default().chars().take(44).collect::<String>()
                        )
                    })
                    .collect::<Vec<_>>();
                let opts = labels
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (i as u32 + 1, n.as_str(), style.item == group[i]))
                    .collect::<Vec<_>>();
                let Some(i) = content_menu(self.h, &opts).checked_sub(1) else { return Ok(()) };
                style.item = group[i as usize].clone();
            }
            _ => return Ok(()),
        }
        let Some((row, slot)) = scene.locate(&group[0]) else { return Ok(()) };
        let group = group.clone();
        let scene = self.s.rack_mut();
        if cmd == 53 && group[0] != style.item && !scene.place(style.item.clone(), row, slot) {
            return Ok(());
        }
        scene.covers.retain(|v| !group.contains(&v.item));
        scene.covers.push(style);
        self.ui.hovered = None;
        self.remember(old);
        self.change()?;
        records::log(&self.root, &format!("叠放外观 操作={cmd}"));
        Ok(())
    }

    /// 支持复用已保存的动态条件，只保存明确命名的检索，不记录输入历史。
    pub(super) fn saved_search(&mut self) -> io::Result<()> {
        self.search_tick()?;
        self.end_search();
        let names = self
            .s
            .searches
            .iter()
            .enumerate()
            .map(|(i, s)| (100 + i as u32, s.name.as_str(), false))
            .collect::<Vec<_>>();
        let mut opts = vec![(1, "保存当前条件…", false), (2, "删除常用搜索…", false), (0, "", false)];
        opts.extend(names.iter().copied());
        opts.push((0, "", false));
        let presets = [
            "今天的截图",
            "上周的Excel",
            "昨天复制的链接",
            "包含订单号的截图",
            "最近修改的便签",
            "未处理的图片",
            "有附注",
            "重要",
            "稍后查看",
            "有提醒",
            "到期",
        ];
        opts.extend(presets.iter().enumerate().map(|(i, s)| (10 + i as u32, *s, false)));
        match popup(self.h, &opts) {
            1 => {
                if self.ui.query.len() > 4096 {
                    return Err(io::Error::other("搜索词过长"));
                }
                let Some(name) = input("保存常用搜索 · 仅记住关键词、时间、类型和收藏筛选", &self.ui.query, false)
                else {
                    return Ok(());
                };
                let name = name.trim();
                if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
                    return Err(io::Error::other("请输入 1 至 32 个可见字符"));
                }
                if let Some(i) = self.s.searches.iter().position(|s| s.name == name) {
                    if !confirm("覆盖同名的搜索条件？") {
                        return Ok(());
                    }
                    self.s.searches.remove(i);
                } else if self.s.searches.len() >= 32 {
                    return Err(io::Error::other("最多保存 32 条搜索"));
                }
                self.s.searches.insert(
                    0,
                    model::SavedSearch {
                        name: name.into(),
                        query: self.ui.query.clone(),
                        kind: self.ui.kind,
                        days: self.ui.days,
                        stars: self.ui.only_favorites,
                        file_date: self.ui.search_file_date.unwrap_or(self.s.use_file_date),
                    },
                );
            }
            2 => {
                if names.is_empty() {
                    self.flash("还没有保存的搜索");
                    return Ok(());
                }
                let Some(i) = content_menu(self.h, &names).checked_sub(100) else { return Ok(()) };
                if !confirm("移除这条搜索条件？原始资料保持不变。") {
                    return Ok(());
                }
                self.s.searches.remove(i as usize);
            }
            n @ 10..=20 => {
                self.ui.query = presets[(n - 10) as usize].to_owned();
                self.ui.only_favorites = false;
                self.ui.kind = 0;
                self.ui.days = 0;
                self.ui.month.clear();
                return Ok(());
            }
            n if n >= 100 => {
                let q = &self.s.searches[(n - 100) as usize];
                self.ui.query.clone_from(&q.query);
                self.ui.kind = q.kind;
                self.ui.days = q.days;
                self.ui.month.clear();
                self.ui.only_favorites = q.stars;
                if self.ui.search_file_date.unwrap_or(self.s.use_file_date) != q.file_date {
                    self.ui.search_file_date = Some(q.file_date);
                    self.ui.dates.clear();
                    self.date_reader = None;
                    self.timer(DATES, 0);
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
        records::log(&self.root, &format!("保存检索条件 条数={}", self.s.searches.len()));
        self.save()
    }

    pub(super) fn smart_rule(&mut self, row: usize) -> io::Result<()> {
        let rod = &self.s.rack().rods[row];
        let names = ["截图", "图片", "文字", "代码", "网址", "文件", "文件夹", "软件"];
        let mut menu = vec![(1, "手动接收 · 清空规则", rod.rule.is_empty()), (0, "", false)];
        for (i, &name) in names.iter().enumerate() {
            menu.push((i as u32 + 2, name, rod.rule.lines().any(|s| s == name)))
        }
        menu.extend([
            (0, "", false),
            (10, "添加扩展名…", false),
            (11, "添加来源应用…", false),
            (12, "添加来源文件夹…", false),
            (13, "查看或编辑全部条件…", false),
        ]);
        let k = popup(self.h, &menu);
        let mut lines: Vec<_> = rod.rule.lines().map(str::to_owned).collect();
        let new = match k {
            1 => {
                lines.clear();
                None
            }
            2..=9 => {
                let name = names[k as usize - 2];
                if lines.iter().any(|s| s == name) {
                    lines.retain(|s| s != name);
                    None
                } else {
                    Some(name.to_owned())
                }
            }
            10 => {
                let Some(ext) = input("文件扩展名 · 例如 pdf", "", false) else { return Ok(()) };
                Some(format!("*.{}", ext.trim().trim_start_matches(['*', '.']).to_ascii_lowercase()))
            }
            11 => {
                let Some(app) = choose(false, "exe") else { return Ok(()) };
                Some(format!("app:{}", Path::new(&app).file_stem().unwrap_or_default().to_string_lossy()))
            }
            12 => directory().map(|dir| format!("folder:{dir}")),
            13 => {
                let Some(rules) = input("每行一个条件，任一匹配 · 上面的杆优先", &rod.rule, true)
                else {
                    return Ok(());
                };
                lines = rules.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
                None
            }
            _ => return Ok(()),
        };
        if let Some(rule) = new {
            if !lines.contains(&rule) {
                lines.push(rule)
            }
        }
        let rules = lines.join("\n");
        if rules == rod.rule {
            return Ok(());
        }
        if rules.len() > 8192
            || lines.iter().any(|v| {
                !(names.contains(&v.as_str())
                    || v.strip_prefix("*.")
                        .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
                    || v.strip_prefix("app:").is_some_and(|s| !s.trim().is_empty())
                    || v.strip_prefix("folder:").is_some_and(|s| Path::new(s).is_absolute()))
            })
        {
            return Err(io::Error::other("请填写类型名、*.扩展名、app:进程名或 folder:完整路径，每行一个"));
        }
        if rod.rule.is_empty()
            && !confirm("此杆会自动挂上符合条件的新内容。同一条内容优先匹配上面的杆，手动拖入的位置优先。继续？")
        {
            return Ok(());
        }
        self.s.rack_mut().rods[row].rule = rules;
        self.invalidate_undo();
        self.change()?;
        records::log(&self.root, &format!("智能接收 杆={row} 条件数={}", lines.len()));
        Ok(())
    }

    pub(super) fn set_temporary(&mut self, it: Item) -> io::Result<()> {
        let start = now();
        let k = popup(
            self.h,
            &[
                (1, "10 分钟后取下", false),
                (2, "1 小时后取下", false),
                (3, "今天结束时取下", false),
                (4, "成功使用一次后取下", false),
                (5, "取消计时 · 保持挂载", false),
            ],
        );
        if k == 0 || self.s.rack().locate(&it).is_none() {
            return Ok(());
        }
        self.remember(self.s.clone());
        let scene = self.s.rack_mut();
        scene.temporary.retain(|t| t.item != it);
        if k != 5 {
            scene.locked.retain(|i| i != &it);
            let until = match k {
                1 => start + 600000,
                2 => start + 3600000,
                3 => midnight(start),
                _ => 0,
            };
            scene.temporary.push(Temporary { item: it, start, until });
        }
        self.change()?;
        records::log(&self.root, &format!("临时挂载 方式={k}"));
        Ok(())
    }
    pub(super) fn used(&mut self, it: &Item) -> io::Result<()> {
        self.used_set(std::slice::from_ref(it))
    }
    pub(super) fn check_organize(&mut self) -> io::Result<()> {
        if self.smart_tick.elapsed() < Duration::from_secs(1)
            || self.down.is_some()
            || self.captured
            || self.recycling.is_some()
            || self.release.is_some()
        {
            return Ok(());
        }
        self.smart_tick = Instant::now();
        if self.s.share_guard {
            self.check_sharing(unsafe { GetForegroundWindow() })?;
        }
        if self.s.presenting {
            return Ok(());
        }
        let at = now();
        // 到期只显示通用提示，不在通知、日志或屏幕共享时显示私人附注。
        if !self.s.focused() && self.note_due > 0 && self.note_due <= at {
            let n = self.s.annotations.values().filter(|a| a.alarm > 0 && a.alarm <= at).count();
            if n > 0 {
                self.flash(&format!("有 {n} 条挂件提醒到期 · 在搜索中输入「到期」"));
                records::log(&self.root, &format!("挂件提醒 到期数={n}"));
            }
            self.note_due = self.s.annotations.values().map(|a| a.alarm).filter(|t| *t > at).min().unwrap_or_default();
        }
        if self.s.clip_pause_until != 0 && self.s.clip_pause_until <= at {
            self.s.clip_pause_until = 0;
            self.read_cancelled = true;
            self.notified = unsafe { GetClipboardSequenceNumber() };
            if self.ui.page == Page::Settings {
                self.paint()?
            }
        }
        let n = self.s.expire_mounts(at);
        if n > 0 {
            self.invalidate_undo();
            self.stop_hover();
            self.ui.remember_selection();
            self.change()?;
            records::log(&self.root, &format!("临时挂件到期 数量={n}"));
        } else if self.ui.page == Page::Rack && !self.s.rack().temporary.is_empty() {
            self.paint()?
        }
        if self.s.focused()
            || self.file_job.is_some()
            || self.ui.page != Page::Hidden
            || self.composer.is_some()
            || self.s.scenes.iter().all(|s| s.foreground.is_empty())
        {
            return Ok(());
        }
        let current = unsafe { GetForegroundWindow() };
        if current.is_null() || current == self.last_app {
            return Ok(());
        }
        self.last_app = current;
        let name = window_app(current);
        if let Some(i) =
            self.s.scenes.iter().position(|s| !s.foreground.is_empty() && s.foreground.eq_ignore_ascii_case(&name))
        {
            if self.s.scene != i {
                self.select_scene(i, false)?;
                records::log(&self.root, &format!("自动切换场景 编号={i}"))
            }
        }
        Ok(())
    }

    pub(super) fn select_scene(&mut self, i: usize, show_rack: bool) -> io::Result<()> {
        if self.s.presenting || i >= self.s.scenes.len() {
            return Ok(());
        }
        self.read_cancelled = true;
        self.discard_scan = true;
        self.s.switch_view(i);
        self.ui.reset_sprites();
        self.group = self.s.rack().active_group.unwrap_or_default();
        self.ui.row = self.s.rack().default;
        self.invalidate_undo();
        self.save()?;
        self.switch_pins();
        if show_rack {
            self.open(Page::Rack)?
        } else if self.toolbox.is_some() || !self.detached.is_empty() {
            // 后台跟随前台应用切换时，已经打开的工具窗口也要同步场景收藏与配色。
            self.paint()?;
        }
        Ok(())
    }
    pub(super) fn scene_config(&mut self, i: usize, command: u32) -> io::Result<()> {
        let scene = &self.s.scenes[i];
        if command == 5 {
            let enable = scene.view.is_none();
            if !enable && !confirm("恢复共用外观、预览和常用工具？此场景的挂件、截图目录和贴图不变。")
            {
                return Ok(());
            }
            self.s.independent_view(i, enable);
        } else if command == 6 {
            let folder = match popup(
                self.h,
                &[
                    (1, "选择本机截图目录…", !scene.capture_folder.is_empty()),
                    (2, "恢复内置截图目录", scene.capture_folder.is_empty()),
                    (3, "打开所选目录", false),
                ],
            ) {
                1 => {
                    let Some(dir) = select_directory("此场景的截图和长图将保存到这里，取下记录时保留文件")
                    else {
                        return Ok(());
                    };
                    if !files::local_entry(Path::new(&dir))?.is_dir() {
                        return Err(io::Error::other("请选择本机普通目录"));
                    }
                    if !confirm("只影响新截图和长截图。文件直接写入所选目录，自动清理只移除记录。继续？")
                    {
                        return Ok(());
                    }
                    dir
                }
                2 => String::new(),
                3 => {
                    let dir = if scene.capture_folder.is_empty() {
                        self.root.join("Captures")
                    } else {
                        PathBuf::from(&scene.capture_folder)
                    };
                    if !dir.is_dir() || !shell(&dir.to_string_lossy(), None) {
                        self.flash("目录不可用或尚未生成截图")
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            };
            self.s.scenes[i].capture_folder = folder;
        } else if command == 3 {
            let (key, mods) = scene.trigger_key;
            let initial = if key == 0 { String::new() } else { desk::key_label(key, mods) };
            let Some(value) = input_dialog("切换到此场景 · 退格清除", &initial, false, true) else {
                return Ok(());
            };
            let binding = parse_hotkey(&value, &self.s, 40 + i)?;
            if scene.trigger_key == binding {
                return Ok(());
            }
            if binding.0 != 0 && self.s.shortcuts {
                unsafe {
                    if RegisterHotKey(self.h, 91, binding.1 | MOD_NOREPEAT, binding.0) == 0 {
                        return Err(io::Error::other("组合键已被占用"));
                    }
                    UnregisterHotKey(self.h, 91);
                }
            }
            self.s.scenes[i].trigger_key = binding;
        } else {
            let name = match popup(self.h, &[(1, "选择应用程序…", false), (2, "清除关联", scene.foreground.is_empty())])
            {
                1 => {
                    let Some(file) = choose(false, "exe") else { return Ok(()) };
                    let name = Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
                    if name.len() > 260
                        || self
                            .s
                            .scenes
                            .iter()
                            .enumerate()
                            .any(|(j, s)| j != i && s.foreground.eq_ignore_ascii_case(&name))
                    {
                        return Err(io::Error::other("应用名过长或已绑定其他场景"));
                    }
                    if !confirm("当前台应用匹配时自动切换场景，目标场景的贴图也会显示。仅在挂架收起时生效。继续？")
                    {
                        return Ok(());
                    }
                    name
                }
                2 => String::new(),
                _ => return Ok(()),
            };
            self.last_app = null_mut();
            self.s.scenes[i].foreground = name;
        }
        self.invalidate_undo();
        self.save()?;
        self.sync();
        records::log(&self.root, &format!("场景配置 编号={i} 操作={command}"));
        self.paint()
    }

    /// 系统演示模式和协助会话是明确的 Windows 信号。可按用户选择再匹配前台会议进程。
    /// 进入后仅允许用户手动退出，信号短暂中断不自动显示私人内容。
    pub(super) fn check_sharing(&mut self, foreground: HWND) -> io::Result<()> {
        #[cfg(windows)]
        use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE};
        if !self.s.share_guard
            || self.s.presenting
            || self.captured
            || self.down.is_some()
            || self.recycling.is_some()
            || self.recorder.as_ref().is_some_and(record::Panel::busy)
        {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        let system = native::in_presentation();
        #[cfg(windows)]
        let system = {
            let mut state = 0;
            unsafe {
                (SHQueryUserNotificationState(&mut state) >= 0 && state == QUNS_PRESENTATION_MODE)
                    || GetSystemMetrics(SM_REMOTECONTROL) != 0
            }
        };
        let matched = system
            || !self.s.meeting_apps.is_empty() && {
                let name = window_app(foreground);
                self.s.meeting_apps.iter().any(|s| name.eq_ignore_ascii_case(s))
            };
        if !matched {
            self.share_ignore = false;
        }
        if matched && !self.share_ignore {
            self.present_mode()?;
            records::log(&self.root, &format!("自动演示保护 系统={system} 生效={}", self.s.presenting));
        }
        Ok(())
    }

    pub(super) fn share_settings(&mut self) -> io::Result<()> {
        let mut rows = vec![
            (
                1,
                if cfg!(windows) {
                    "系统演示或远程协助时自动保护"
                } else {
                    "镜像显示器或指定应用在前台时保护"
                },
                self.s.share_guard,
            ),
            (2, "添加前台会议应用…", false),
            (3, "清空应用名单", false),
        ];
        rows.extend(self.s.meeting_apps.iter().enumerate().map(|(i, n)| (10 + i as u32, n.as_str(), true)));
        match popup(self.h, &rows) {
            1 => {
                if !self.s.share_guard && !confirm("自动进入演示模式会隐藏挂架、贴图和工具，暂停收集。第三方共享不一定上报，必要时请手动开启。退出请右键托盘。"){return Ok(())}
                self.s.share_guard = !self.s.share_guard;
            }
            2 => {
                let Some(path) = choose(false, "exe") else { return Ok(()) };
                let name = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
                if name.is_empty() || name == "clothesrack" || self.s.meeting_apps.len() >= 16 {
                    return Err(io::Error::other("请选择其他应用，最多添加 16 项"));
                }
                if !self.s.meeting_apps.contains(&name)
                    && confirm("该应用进入前台时就自动保护，即使没有开始共享。仅保存进程名，继续？")
                {
                    self.s.meeting_apps.push(name);
                    self.s.share_guard = true;
                }
            }
            3 => self.s.meeting_apps.clear(),
            n if n >= 10 => {
                self.s.meeting_apps.remove(n as usize - 10);
            }
            _ => return Ok(()),
        }
        self.share_ignore = false;
        self.change()?;
        records::log(&self.root, &format!("共享保护 开启={} 应用数={}", self.s.share_guard, self.s.meeting_apps.len()));
        Ok(())
    }

    /// 演示只在当前会话生效。已有专注时长、收集偏好和各贴图的可见性都不改写。
    pub(super) fn present_mode(&mut self) -> io::Result<()> {
        if self.s.presenting {
            self.s.presenting = false;
            self.share_ignore = true;
            for p in &self.pins {
                if self.presentation_pins.contains(&p.hwnd) {
                    p.visible(true)
                }
            }
            self.presentation_pins.clear();
        } else {
            if self.recycling.is_some()
                || self.captured
                || self.down.is_some()
                || self.recorder.as_ref().is_some_and(record::Panel::busy)
            {
                self.flash("请先完成当前操作");
                return Ok(());
            }
            if self.pins_dirty {
                self.save_pins()
            }
            if self.pins_dirty {
                return Err(io::Error::other("贴图尚未保存，进入演示前请检查数据目录"));
            }
            self.close();
            self.dismiss_shot();
            self.discard_qr = true;
            self.ocr_reader = None;
            hide(self.tip);
            self.timer(LATER, 0);
            for win in &mut self.detached {
                win.hide_for_presentation()
            }
            if let Some(win) = &mut self.toolbox {
                win.hide_for_presentation()
            }
            self.s.presenting = true;
            self.presentation_pins =
                self.pins.iter().filter(|p| unsafe { IsWindowVisible(p.hwnd) != 0 }).map(|p| p.hwnd).collect();
            for p in &self.pins {
                p.visible(false)
            }
        }
        self.sync();
        self.sync_sticky()?;
        records::log(&self.root, &format!("演示模式 开启={}", self.s.presenting));
        self.flash(if self.s.presenting { "演示中 · 右键托盘可退出" } else { "已退出演示模式" });
        Ok(())
    }

    pub(super) fn clip_settings(&mut self, a: Act) -> io::Result<()> {
        match a {
            Act::ClipPause => {
                let p = popup(
                    self.h,
                    &[
                        (1, "暂停 15 分钟", false),
                        (2, "暂停 1 小时", false),
                        (3, "暂停到今天结束", false),
                        (4, "恢复收集", self.s.clip_pause_until == 0),
                    ],
                );
                self.s.clip_pause_until = match p {
                    1 => now() + 900000,
                    2 => now() + 3600000,
                    3 => midnight(now()),
                    4 => 0,
                    _ => return Ok(()),
                };
                self.read_cancelled = true;
                self.notified = unsafe { GetClipboardSequenceNumber() };
                self.timer(DEFER, if self.reading.is_some() { 55 } else { 0 });
            }
            Act::IgnoreWords => {
                let Some(v) =
                    input("不收集包含这些字词的内容 · 每行一条，区分大小写", &self.s.ignore_phrases.join("\n"), true)
                else {
                    return Ok(());
                };
                let rows: Vec<_> = v.lines().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned).collect();
                if rows.len() > 100 || rows.iter().any(|s| s.len() > 512) {
                    return Err(io::Error::other("最多 100 条，每条不超过 512 字节"));
                }
                self.s.ignore_phrases = rows;
                self.read_cancelled = true;
                self.notified = unsafe { GetClipboardSequenceNumber() };
            }
            Act::Separator => {
                let Some(v) = input(
                    r"合并复制分隔符 · \n 换行，\t 制表符",
                    &self.s.merge_separator.replace('\n', r"\n").replace('\t', r"\t"),
                    false,
                ) else {
                    return Ok(());
                };
                if v.len() > 256 {
                    return Err(io::Error::other("分隔符过长"));
                }
                self.s.merge_separator = v.replace(r"\n", "\n").replace(r"\t", "\t");
            }
            Act::Template => {
                let Some(v) = input("新建常用模板 · 双花括号内填写变量名", "{{日期}} {{星期}}  {{姓名}}，你好", true)
                else {
                    return Ok(());
                };
                let Some(id) = self.s.add_text(v) else { return Ok(()) };
                self.s.favorites.insert(Item::Note(id));
                self.invalidate_undo();
                self.flash("已加入常用文字，可从托盘调用")
            }
            _ => return Ok(()),
        }
        records::log(&self.root, &format!("剪贴板偏好 操作={a:?}"));
        self.change()
    }
}

impl App {
    /// 以杆和杆内顺序为准，避免 HashSet 的遍历顺序影响复制、插入和分组。
    pub(super) fn picked_rack(&self) -> Vec<Item> {
        self.s
            .rack()
            .rods
            .iter()
            .flat_map(|r| &r.items)
            .filter(|v| self.ui.rack_selection.contains(*v))
            .cloned()
            .collect()
    }
    pub(super) fn pick_card(&mut self, row: usize, index: usize, range: bool) -> io::Result<()> {
        let Some(rod) = self.s.rack().rods.get(row) else { return Ok(()) };
        let Some(it) = rod.items.get(index) else { return Ok(()) };
        if let Some(first) =
            self.ui.anchor_item.as_ref().filter(|_| range).and_then(|v| rod.items.iter().position(|it| it == v))
        {
            self.ui.rack_selection.extend(rod.items[first.min(index)..=first.max(index)].iter().cloned());
        } else if !self.ui.rack_selection.insert(it.clone()) {
            self.ui.rack_selection.remove(it);
        }
        self.ui.anchor_item = Some(it.clone());
        self.stop_hover();
        self.ui.hot = Act::None;
        self.paint()
    }
    /// 只从命中矩形选择可见挂件，后排被前排遮住的卡片不会被误选。
    pub(super) fn select_rect(&mut self, r: Area) {
        for &(b, a) in &self.ui.hits {
            let Act::Card(row, index) = a else { continue };
            if b.h < 1 || b.x >= r.x + r.w || b.y >= r.y + r.h || b.x + b.w <= r.x || b.y + b.h <= r.y {
                continue;
            }
            let left = r.x.max(b.x);
            let top = r.y.max(b.y);
            let right = (r.x + r.w).min(b.x + b.w);
            let bottom = (r.y + r.h).min(b.y + b.h);
            let visible=[top,(top+bottom)/2,bottom-1].into_iter().any(|y|
                [left,(left+right)/2,right-1].into_iter().any(|x|matches!(hit(&self.ui.hits,x,y),Act::Card(rr,i)|Act::Clip(rr,i)|Act::Remove(rr,i) if rr==row && i==index)));
            if !visible {
                continue;
            }
            if let Some(it) = self.s.rack().rods.get(row).and_then(|v| v.items.get(index)) {
                self.ui.rack_selection.insert(it.clone());
            }
        }
    }
    pub(super) fn rack_menu(&mut self) -> io::Result<()> {
        let picked = self.picked_rack();
        if picked.is_empty() {
            return Ok(());
        }
        let mut menu = vec![(1, "复制所选    Ctrl+C", false), (2, "移到其他杆…", false), (5, "发送到工具", false)];
        if picked.len() > 1 {
            menu.push((3, "叠放为一组    Ctrl+G", false))
        }
        if self.s.rack().bundles.iter().any(|g| g.iter().any(|it| self.ui.rack_selection.contains(it))) {
            menu.push((7, "取消叠放    Ctrl+Shift+G", false))
        }
        menu.push((8, "导出副本…    Ctrl+S", false));
        menu.extend([(4, "取下所选，保留原件", false), (6, "取消选择    Esc", false)]);
        self.rack_action(popup(self.h, &menu) as usize)
    }
    pub(super) fn text_for(&self, items: &[Item]) -> String {
        items
            .iter()
            .map(|it| if matches!(it, Item::Note(_)) { it.name(&self.s) } else { it.path() })
            .collect::<Vec<_>>()
            .join(&self.s.merge_separator)
    }
    pub(super) fn copy_rack(&mut self, items: &[Item]) -> io::Result<()> {
        if let [one @ (Item::Image(_) | Item::Note(_))] = items {
            return self.copy(one);
        }
        let files = items.iter().all(|it| matches!(it, Item::Image(_) | Item::File(_)));
        let ok = if files {
            copy_paths(self.h, &items.iter().map(Item::path).collect::<Vec<_>>())
        } else {
            copy_text(self.h, &self.text_for(items))
        };
        if ok {
            self.notified = unsafe { GetClipboardSequenceNumber() };
            self.used_set(items)?;
        }
        if !ok || if files { self.s.image_feedback } else { self.s.text_feedback } {
            self.flash(&if ok {
                format!("已复制 {} 项", items.len())
            } else {
                "剪贴板暂时无法写入，请重试".into()
            })
        }
        Ok(())
    }
    /// 拖回篮子或信封仅取下，绝不走删除截图和文字的流程。
    pub(super) fn unmount_set(&mut self, items: &[Item], target: Option<Page>) -> io::Result<()> {
        if target.is_some_and(|page| {
            !items.iter().all(|it| matches!((page, it), (Page::Images, Item::Image(_)) | (Page::Texts, Item::Note(_))))
        }) {
            self.flash("图片放回篮子，文字放回信封");
            return self.paint();
        }
        let previous = self.s.clone();
        for it in items {
            if let Item::Image(path) = it {
                if !self.s.images.contains(path) {
                    self.s.collect(path.clone(), false, false);
                }
            }
            self.s.rack_mut().remove(it)
        }
        self.remember(previous);
        self.stop_hover();
        self.ui.rack_selection.clear();
        self.ui.hovered = None;
        self.change()?;
        records::log(&self.root, &format!("挂件取下 已保留原件 数量={}", items.len()));
        Ok(())
    }
    pub(super) fn move_cards(&mut self, items: &[Item], to: usize, x: Option<i32>) -> io::Result<()> {
        let Some(row) = self.s.rack().rods.get(to) else { return self.paint() };
        let slot = x.filter(|_| self.ui.order_x.iter().any(|p| p.0 == to)).map_or(usize::MAX, |x| {
            self.ui
                .order_x
                .iter()
                .filter(|&&(r, i, center)| {
                    r == to && center < x && row.items.get(i).is_some_and(|it| !items.contains(it))
                })
                .count()
        });
        let before = self.s.clone();
        // 手动移动单个成员时从叠放中分离。整组拖动则保留原分组。
        if !self.s.rack_mut().move_set(items, to, slot) {
            self.flash("目标杆空间不足，已全部留在原位");
            return self.paint();
        }
        self.s.rack_mut().separate_members(items);
        if self.s.rack() != before.rack() {
            self.remember(before);
            self.ui.row = to;
            self.ui.target = to;
            self.ui.rack_selection.clear();
            self.ui.offset = self.ui.offsets.get(&(self.s.rack().id, to)).copied().unwrap_or(0);
            self.ui.hovered = None;
            self.save()?;
            records::log(&self.root, &format!("移动挂件 目标杆={to} 数量={}", items.len()));
        }
        self.paint()
    }
    pub(super) fn rack_action(&mut self, op: usize) -> io::Result<()> {
        let picked = self.picked_rack();
        if picked.is_empty() || self.recycling.is_some() {
            return self.paint();
        }
        match op {
            1 => return self.copy_rack(&picked),
            2 => {
                if let Some(to) = self.pick_row() {
                    return self.move_cards(&picked, to, None);
                }
            }
            3 | 7 => {
                let previous = self.s.clone();
                let scene = self.s.rack_mut();
                if op == 3 {
                    if picked.len() < 2 {
                        self.flash("请先选择两件或更多挂件");
                        return Ok(());
                    }
                    let (to, slot) = scene.locate(&picked[0]).unwrap();
                    if !picked.iter().all(|it| scene.rods[to].items.contains(it)) {
                        self.flash("请将挂件移到同一杆后叠放");
                        return Ok(());
                    }
                    if !scene.move_set(&picked, to, slot) {
                        return Ok(());
                    }
                }
                scene.covers.retain(|v| {
                    !scene.bundles.iter().any(|b| b.contains(&v.item) && b.iter().any(|it| picked.contains(it)))
                });
                scene.bundles.retain(|g| !g.iter().any(|it| picked.contains(it)));
                if op == 3 {
                    scene.bundles.push(picked)
                }
                if scene != previous.rack() {
                    self.remember(previous);
                    self.ui.rack_selection.clear();
                    self.ui.hovered = None;
                    self.stop_hover();
                    records::log(
                        &self.root,
                        &format!("调整叠放 创建={} 组数={}", op == 3, self.s.rack().bundles.len()),
                    );
                    return self.change();
                }
            }
            4 => return self.unmount_set(&picked, None),
            5 => return self.send_items(picked),
            8 => {
                let (mut paths, mut texts) = (Vec::new(), Vec::new());
                for item in &picked {
                    match item {
                        Item::Note(_) | Item::Link(_) => texts.push(item.name(&self.s).to_owned()),
                        Item::File(path) | Item::Image(path) => paths.push(path.clone()),
                    }
                }
                if paths.iter().any(|v| Path::new(v).is_dir())
                    && !confirm("所选文件夹中的所有子文件也会复制到新目录，继续导出吗？")
                {
                    return Ok(());
                }
                return self.start_files(paths, files::Task::RackCopy(texts));
            }
            6 => {
                self.ui.rack_selection.clear();
                self.ui.anchor_item = None;
            }
            _ => {}
        }
        self.paint()
    }
    pub(super) fn used_set(&mut self, items: &[Item]) -> io::Result<()> {
        if let Some(last) = items.last() {
            self.ui.last_used = Some((last.clone(), Instant::now()))
        }
        let remove = self
            .s
            .rack()
            .temporary
            .iter()
            .filter(|t| t.until == 0 && items.contains(&t.item))
            .map(|t| t.item.clone())
            .collect::<Vec<_>>();
        if !remove.is_empty() {
            self.unmount_set(&remove, None)?
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_number_per_template_and_no_change_for_literal() {
        let mut n = None;
        assert_eq!(fill_template("{{编号}} / {{counter}} / {{编号}}", &mut n, 41).unwrap().unwrap(), "042 / 042 / 042");
        assert_eq!(n, Some(42));
        assert!(fill_template("{{编号}}", &mut None, u64::MAX).is_err());
        let mut n = None;
        assert_eq!(fill_template("今天", &mut n, 11).unwrap(), Some("今天".into()));
        assert_eq!(n, None);
    }
    #[test]
    fn order_and_ephemeral_mounts_retain_sources() {
        let mut s = State::default();
        let id = s.add_text("fn f() { }".into()).unwrap();
        let item = Item::Note(id);
        assert_eq!(s.route(&item, ""), None);
        s.rack_mut().rods[0].rule = "代码\n*.txt".into();
        s.rack_mut().rods.push(Rod {
            marker: None,
            name: "测试".into(),
            items: vec![],
            pull_locked: false,
            collapsed: false,
            rule: "文字\n图片\napp:edge\nfolder:D:\\demo".into(),
        });
        assert_eq!(s.route(&item, ""), Some(0));
        assert_eq!(s.route(&Item::File(r"D:\demo\sub\a.zip".into()), ""), Some(1));
        assert_eq!(s.route(&Item::File(r"D:\demo2\sub\a.zip".into()), ""), None);
        assert_eq!(s.route(&Item::File(r"D:\demo\sub\a.TXT".into()), ""), Some(0));
        assert_eq!(s.route(&Item::Link("https://example.org".into()), "Edge"), Some(1));
        assert!(s.collect(r"D:\demo\p.png".into(), true, true));
        assert_eq!(s.rack().rods[1].items.len(), 1);
        s.rack_mut().place(item.clone(), 0, 0);
        s.rack_mut().temporary.push(Temporary { item: item.clone(), start: 1, until: 3000 });
        s.rack_mut().temporary.push(Temporary { item: Item::Image(r"D:\demo\p.png".into()), start: 1, until: 0 });
        assert_eq!(s.expire_mounts(2999), 0);
        assert_eq!(s.expire_mounts(3000), 1);
        assert!(s.rack().locate(&item).is_none() && s.rack().rods[1].items.len() == 1);
        assert_eq!(s.texts.len(), 1);
        assert_eq!(s.images.len(), 1);
        assert_eq!(s.owned.len(), 1);
        let t = midnight(now());
        assert_ne!(date(t - 1), date(t));
        assert!(expand_template("{{日期}} {{time}}").starts_with(&date(now())));
        assert_eq!(expand_template("{{other}}"), "{{other}}");
    }
}
