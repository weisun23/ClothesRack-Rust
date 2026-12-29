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
pub(super) fn fill_template(value: &str) -> io::Result<Option<String>> {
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
            let Some(v) = input(&format!("填写模板变量 · {key}"), "", false) else { return Ok(None) };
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
        let at = now();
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
        self.s.scene = i;
        self.group = self.s.rack().active_group.unwrap_or_default();
        self.ui.row = self.s.rack().default;
        self.invalidate_undo();
        self.save()?;
        self.switch_pins();
        if show_rack {
            self.open(Page::Rack)?
        }
        Ok(())
    }
    pub(super) fn scene_config(&mut self, i: usize, command: u32) -> io::Result<()> {
        let scene = &self.s.scenes[i];
        if command == 3 {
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

    /// 演示只在当前会话生效。已有专注时长、收集偏好和各贴图的可见性都不改写。
    pub(super) fn present_mode(&mut self) -> io::Result<()> {
        if self.s.presenting {
            self.s.presenting = false;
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
        for group in &mut self.s.rack_mut().bundles {
            if !group.iter().all(|m| items.contains(m)) {
                group.retain(|it| !items.contains(it))
            }
        }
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
