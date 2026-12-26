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
    value.replace("{{日期}}", &day).replace("{{date}}", &day).replace("{{时间}}", &time).replace("{{time}}", &time)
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
        if self.s.rack().temporary.iter().any(|t| t.item == *it && t.until == 0) {
            self.remember(self.s.clone());
            self.s.rack_mut().remove(it);
            self.change()?;
            records::log(&self.root, "使用后取下挂件，保留原件")
        }
        Ok(())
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
            if self.recycling.is_some() || self.captured || self.down.is_some() {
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
            if let Some(win) = &self.toolbox {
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
                let Some(v) = input("新建常用模板 · {{日期}} 和 {{时间}} 在使用时替换", "{{日期}} {{时间}}  ", true)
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
            name: "测试".into(),
            items: vec![],
            pull_locked: false,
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
