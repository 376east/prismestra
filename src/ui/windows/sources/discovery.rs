//! Explicit metadata selection. Adopting a candidate edits a draft only.
use super::*;
use crate::app::sensor_discovery::{self, Outcome};
pub(super) const SCAN: i32 = 1140;
pub(super) const CANCEL: i32 = 1141;
pub(super) const ADOPT: i32 = 1142;
pub(super) const DETAIL: i32 = 1143;

pub(super) enum ScanStatus {
    Idle,
    Pending,
    Cancelling,
    Ready(usize),
    Failed(String),
    Cancelled,
    Fixture,
}

impl ScanStatus {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::Idle | Self::Cancelled => "idle",
            Self::Pending | Self::Cancelling => "scanning",
            Self::Ready(_) | Self::Fixture => "ready",
            Self::Failed(_) => "failed",
        }
    }

    fn caption(&self, language: Language, available: bool) -> String {
        match self {
            Self::Idle if available => language.text(
                "Нажмите «Найти датчики», чтобы получить метаданные устройств.",
                "Select Find sensors to get device metadata.",
            ).into(),
            Self::Idle => language.text(
                "Поиск оборудования недоступен в режиме предпросмотра. Можно добавить датчик вручную.",
                "Sensor discovery is unavailable in preview. Add a sensor manually.",
            ).into(),
            Self::Pending => language.text("Поиск метаданных устройств…", "Searching for device metadata…").into(),
            Self::Cancelling => language.text(
                "Отмена: ожидаю завершения уже начатого запроса…",
                "Cancelling after the current query finishes…",
            ).into(),
            Self::Ready(count) => match language {
                Language::En => format!("Candidates found: {count}. Discovery checks device metadata only."),
                Language::Ru => format!("Найдено кандидатов: {count}. Поиск проверяет только метаданные устройств."),
            },
            Self::Failed(error) => {
                let caption = language.text("Поиск не завершён", "Discovery failed");
                format!("{caption}: {error}")
            }
            Self::Cancelled => language.text("Поиск отменён.", "Discovery cancelled.").into(),
            Self::Fixture => language.text(
                "Стенд: метаданные четырёх тестовых кандидатов.",
                "Test fixture: metadata for four simulated candidates.",
            ).into(),
        }
    }
}

pub(super) fn is_control(id: i32) -> bool {
    (SCAN..=DETAIL).contains(&id)
}
impl App {
    pub(super) fn build_source_discovery(&mut self, parent: HWND) -> Result<(), String> {
        let language = self.language;
        for (id, text) in [
            (SCAN, language.text("Найти датчики", "Find sensors")),
            (CANCEL, language.text("Отменить поиск", "Cancel discovery")),
            (
                ADOPT,
                language.text("Настроить выбранный", "Configure selected sensor"),
            ),
        ] {
            self.control(parent, id, "BUTTON", text, BS_PUSHBUTTON as u32)?;
        }
        self.control(
            parent,
            DETAIL,
            "EDIT",
            "",
            ES_MULTILINE as u32
                | ES_READONLY as u32
                | ES_AUTOVSCROLL as u32
                | WS_VSCROLL
                | WS_BORDER,
        )?;
        unsafe {
            SendMessageW(self.h(DETAIL), EM_SETLIMITTEXT, 32760, 0);
        }
        Ok(())
    }
    pub(super) fn source_discovery_layout(&self, w: i32, h: i32) {
        let right = CONTENT_LEFT + 250;
        let width = w - right - 24;
        self.pos(SCAN, CONTENT_LEFT, h - 104, 226, 32);
        self.pos(INFO, right, 182, width, 38);
        self.pos(DETAIL, right, 230, width, (h - 350).max(180));
        self.pos(ADOPT, right, h - 104, 220, 32);
        self.pos(CANCEL, right + 230, h - 104, (width - 230).max(100), 32);
    }
    pub(in super::super) fn select_source_discovery(&mut self) {
        unsafe {
            SendMessageW(self.h(MODE), CB_SETCURSEL, 2, 0);
        }
        self.refresh_sources();
        self.sources_layout(
            (i64::from(self.width) * 96 / i64::from(self.dpi)) as i32,
            (i64::from(self.height) * 96 / i64::from(self.dpi)) as i32,
        );
        self.show_page();
    }
    pub(super) fn refresh_source_discovery(&self) {
        let language = self.language;
        if let Some(inventory) = &self.sources.inventory {
            for candidate in &inventory.candidates {
                let state = match candidate.draft.as_ref() {
                    None => language.text("Не поддержан", "Unsupported"),
                    Some(d) if d.target().is_err() => {
                        language.text("Нужен модуль", "Module required")
                    }
                    Some(_) => language.text("Точный ID", "Exact match"),
                };
                unsafe {
                    SendMessageW(
                        self.h(LIST),
                        LB_ADDSTRING,
                        0,
                        wide(&format!("{state} · {}", candidate.label)).as_ptr() as isize,
                    );
                }
            }
            unsafe {
                SendMessageW(self.h(LIST), LB_SETCURSEL, 0, 0);
            }
        }
        self.refresh_source_discovery_details();
    }
    pub(super) fn refresh_source_discovery_details(&self) {
        let language = self.language;
        let scan_message = self
            .sources
            .scan_status
            .caption(language, self.sources.scan_factory.is_some());
        let caption = self.wrap_control_text(
            INFO,
            &scan_message,
            px(
                ((i64::from(self.width) * 96 / i64::from(self.dpi)) as i32 - CONTENT_LEFT - 282)
                    .max(1),
                self.dpi,
            ),
        );
        if self.text(INFO) != caption {
            self.set_text(INFO, &caption);
        }
        let index = usize::try_from(unsafe { SendMessageW(self.h(LIST), LB_GETCURSEL, 0, 0) }).ok();
        let candidate = self
            .sources
            .inventory
            .as_ref()
            .and_then(|i| index.and_then(|n| i.candidates.get(n)));
        let mut detail = String::new();
        if let Some(candidate) = candidate {
            detail.push_str(&format!("{}\r\n{}\r\n", candidate.label, candidate.detail));
            if let Some(draft) = &candidate.draft {
                for (label, value) in draft_labels(draft, language).iter().zip(&draft.values) {
                    if !label.is_empty() {
                        detail.push_str(&format!(
                            "\r\n{label}: {}",
                            if value.is_empty() {
                                language.text("не выбран", "not selected")
                            } else {
                                value
                            }
                        ));
                    }
                }
                detail.push_str(language.text(
                    "\r\n\r\n«Настроить выбранный» перенесёт метаданные в форму. Сохранение и чтение выполняются отдельно.",
                    "\r\n\r\nConfigure selected sensor copies metadata into the form. Save the sensor and start readings separately.",
                ));
            }
        } else if self.sources.inventory.is_none() {
            detail.push_str(&format!("{scan_message}\r\n\r\n"));
            detail.push_str(language.text(
                "Поиск получает метаданные устройств.\r\n\r\nNVIDIA: требуется API производителя.\r\nCPU: CPUID и топология Windows. Для Tctl нужен один процессор AMD семейства 17h–1Ah.\r\nTT Liquid: точный MI00 и полные сведения о возможностях HID.\r\nDDR5: укажите адрес SMBus вручную.",
                "Discovery reads device metadata.\r\n\r\nNVIDIA: requires the vendor API.\r\nCPU: uses CPUID and Windows topology. Tctl requires one AMD CPU package from families 17h–1Ah.\r\nTT Liquid: requires the exact MI00 interface and complete HID capabilities.\r\nDDR5: enter the SMBus address manually.",
            ));
        } else {
            detail.push_str(language.text(
                "В этом поиске нет подходящих кандидатов.",
                "Discovery found no suitable candidates.",
            ));
        }
        if let Some(inventory) = &self.sources.inventory
            && !inventory.issues.is_empty()
        {
            detail.push_str(language.text(
                "\r\n\r\nОграничения и ошибки поиска:",
                "\r\n\r\nDiscovery limitations and errors:",
            ));
            for issue in &inventory.issues {
                detail.push_str(&format!("\r\n• {issue}"));
            }
        }
        let width =
            (i64::from(self.width) * 96 / i64::from(self.dpi)) as i32 - CONTENT_LEFT - 250 - 48;
        let detail = self.wrap_control_text(
            DETAIL,
            &detail.replace("\r\n", "\n"),
            px(width.max(1), self.dpi),
        );
        if self.text(DETAIL) != detail {
            self.set_text(DETAIL, &detail);
        }
        unsafe {
            EnableWindow(
                self.h(SCAN),
                i32::from(
                    self.sources.scan.is_idle()
                        && self.sources.scan_factory.is_some()
                        && !self.shutdown.active(),
                ),
            );
            EnableWindow(
                self.h(CANCEL),
                i32::from(!self.sources.scan.is_idle() && !self.shutdown.active()),
            );
            EnableWindow(
                self.h(ADOPT),
                i32::from(
                    self.sources.scan.is_idle()
                        && candidate.is_some_and(|c| c.draft.is_some())
                        && !self.shutdown.active(),
                ),
            );
        }
    }
    pub(in super::super) fn poll_source_discovery(&mut self) -> bool {
        let Some(outcome) = self.sources.scan.poll() else {
            return false;
        };
        match outcome {
            Outcome::Ready {
                generation: _,
                inventory,
            } => {
                self.sources.scan_status = ScanStatus::Ready(inventory.candidates.len());
                self.sources.inventory = Some(inventory);
            }
            Outcome::Failed {
                generation: _,
                error,
            } => {
                self.sources.inventory = None;
                self.sources.scan_status = ScanStatus::Failed(error);
            }
            Outcome::Cancelled { generation: _ } => {
                self.sources.inventory = None;
                self.sources.scan_status = ScanStatus::Cancelled;
            }
        }
        if self.page == Page::Sources && self.source_discovery_mode() {
            self.refresh_sources();
            self.show_page();
        }
        true
    }
    pub(in crate::ui::windows) fn begin_sensor_discovery(&mut self) -> Result<(), String> {
        let factory = self.sources.scan_factory.clone().ok_or(self.language.text(
            "Поиск недоступен в режиме предпросмотра.",
            "Discovery is unavailable in preview.",
        ))?;
        self.sources.scan.start(factory)?;
        self.sources.inventory = None;
        self.sources.scan_status = ScanStatus::Pending;
        Ok(())
    }

    pub(super) fn source_discovery_command(
        &mut self,
        id: i32,
        notice: u16,
    ) -> Result<bool, String> {
        if !self.source_discovery_mode() {
            return Ok(false);
        }
        let language = self.language;
        match id {
            LIST if notice == LBN_SELCHANGE as u16 => self.refresh_source_discovery_details(),
            SCAN if notice == BN_CLICKED as u16 => {
                self.begin_sensor_discovery()?;
                self.refresh_sources();
            }
            CANCEL if notice == BN_CLICKED as u16 => {
                self.sources.scan.cancel();
                self.sources.scan_status = ScanStatus::Cancelling;
                self.refresh_source_discovery_details();
            }
            ADOPT if notice == BN_CLICKED as u16 => {
                if !self.sources.scan.is_idle() {
                    return Err(language
                        .text(
                            "Дождитесь завершения поиска.",
                            "Wait for discovery to finish.",
                        )
                        .into());
                }
                let index =
                    usize::try_from(unsafe { SendMessageW(self.h(LIST), LB_GETCURSEL, 0, 0) })
                        .map_err(|_| language.text("Выберите устройство.", "Select a device."))?;
                let draft = self
                    .sources
                    .inventory
                    .as_ref()
                    .and_then(|i| i.candidates.get(index))
                    .and_then(|c| c.draft.clone())
                    .ok_or(language.text(
                        "Этот кандидат не поддерживается или неоднозначен.",
                        "The selected candidate is unsupported or ambiguous.",
                    ))?;
                if self
                    .sources
                    .catalog
                    .sources
                    .iter()
                    .any(|s| s.id == draft.id)
                {
                    return Err(language
                        .text(
                            "Такой идентификатор уже сохранён. Выберите его в разделе «Датчики».",
                            "This sensor is already saved. Select it in Sensors.",
                        )
                        .into());
                }
                self.sources.selected = None;
                self.sources.baseline = Draft::new(draft.family);
                self.sources.draft = draft;
                unsafe {
                    SendMessageW(self.h(MODE), CB_SETCURSEL, 0, 0);
                }
                self.refresh_sources();
                self.layout(self.width, self.height);
                self.status = language
                    .text(
                        "Метаданные перенесены в форму. Проверьте поля и сохраните датчик.",
                        "Device metadata copied. Review the fields and save the sensor.",
                    )
                    .into();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn fixture() -> Result<sensor_discovery::Inventory, String> {
    use crate::{
        lcd::hid_policy::Descriptor,
        sensors::{amd, ddr5, nvidia},
    };
    sensor_discovery::collect(sensor_discovery::Metadata {
        nvidia: Ok(vec![nvidia::PciIdentity {
            device_id: 0x123410de,
            subsystem_id: 7,
            revision_id: 1,
            extended_device_id: 9,
        }]),
        cpu: Ok(amd::CpuIdentity {
            vendor: *b"GenuineIntel",
            signature: 0x000006a0,
            packages: 1,
        }),
        ddr5: Ok(vec![ddr5::Binding {
            controller: [
                u64::from_le_bytes(*b"PIIX4\0\0\0"),
                0xb00,
                0x11223344790b1022,
            ],
            port: 0,
            address: 0x50,
        }]),
        liquid: Ok(vec![Descriptor {
            path: r"\\?\hid#vid_264a&pid_233c&mi_00#stand-liquid#{synthetic}".into(),
            vid: 0x264a,
            pid: 0x233c,
            usage_page: 0xff06,
            usage: 1,
            input_len: 441,
            output_len: 441,
            feature_len: 0,
            input_buttons: 0,
            output_buttons: 0,
            input_ids: vec![0],
            output_ids: vec![0],
        }]),
    })
}
pub(super) fn exercise(a: &mut App) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let old_factory = a.sources.scan_factory.take();
    a.page = Page::Sources;
    a.sources.scan_factory = Some(Arc::new(|_| fixture()));
    a.select_source_discovery();
    let catalog = a.sources.catalog.clone();
    let stored = std::fs::read(&a.sources.path).map_err(|e| e.to_string())?;
    a.sources_command(SCAN, BN_CLICKED as u16)?;
    let end = Instant::now() + std::time::Duration::from_secs(3);
    while !a.sources.scan.is_idle() {
        a.poll_source_discovery();
        if Instant::now() >= end {
            return Err("Source discovery UI did not reap metadata worker".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let inventory = a
        .sources
        .inventory
        .as_ref()
        .ok_or("Source inventory missing")?;
    let unsupported = inventory
        .candidates
        .iter()
        .position(|c| c.draft.is_none())
        .ok_or("Unsupported CPU not shown")?;
    let gpu = inventory
        .candidates
        .iter()
        .position(|c| c.draft.as_ref().is_some_and(|d| d.family == Family::Nvidia))
        .ok_or("Detected GPU missing")?;
    unsafe {
        SendMessageW(a.h(LIST), LB_SETCURSEL, unsupported, 0);
    }
    if a.sources_command(ADOPT, BN_CLICKED as u16).is_ok() {
        return Err("Unsupported source was adopted".into());
    }
    unsafe {
        SendMessageW(a.h(LIST), LB_SETCURSEL, gpu, 0);
    }
    a.sources_command(ADOPT, BN_CLICKED as u16)?;
    if a.sources.catalog != catalog
        || std::fs::read(&a.sources.path).map_err(|e| e.to_string())? != stored
        || !a.sources.registry.lock().unwrap().status().is_empty()
        || a.guard_sources_exit().is_ok()
    {
        return Err("Metadata adoption saved, activated or lost its dirty draft".into());
    }
    a.sources_command(SAVE_SOURCE, BN_CLICKED as u16)?;
    let saved = a.sources.catalog.clone();
    let stored = std::fs::read(&a.sources.path).map_err(|e| e.to_string())?;
    a.select_source_discovery();
    unsafe {
        SendMessageW(a.h(LIST), LB_SETCURSEL, gpu, 0);
    }
    if a.sources_command(ADOPT, BN_CLICKED as u16).is_ok()
        || a.sources.catalog != saved
        || std::fs::read(&a.sources.path).map_err(|e| e.to_string())? != stored
    {
        return Err("Discovery replaced saved source preferences".into());
    }
    unsafe {
        SendMessageW(a.h(MODE), CB_SETCURSEL, 0, 0);
    }
    a.refresh_sources();
    a.sources_command(REMOVE, BN_CLICKED as u16)?;
    if a.sources.catalog != catalog {
        return Err("Discovery source removal changed unrelated preferences".into());
    }
    let entered = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    let gate = release.clone();
    let active = entered.clone();
    a.sources.scan_factory = Some(Arc::new(move |_| {
        active.store(true, Ordering::Release);
        let end = Instant::now() + std::time::Duration::from_secs(3);
        while !gate.load(Ordering::Acquire) {
            if Instant::now() >= end {
                return Err("Fixed metadata gate timed out".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        fixture()
    }));
    a.select_source_discovery();
    a.sources_command(SCAN, BN_CLICKED as u16)?;
    let end = Instant::now() + std::time::Duration::from_secs(2);
    while !entered.load(Ordering::Acquire) {
        if Instant::now() >= end {
            return Err("Fixed metadata call did not enter".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.sources_command(CANCEL, BN_CLICKED as u16)?;
    let rejected = a.sources_command(SCAN, BN_CLICKED as u16).is_err()
        && !a.sources.scan.is_idle()
        && !a.poll_source_discovery();
    release.store(true, Ordering::Release);
    while !a.sources.scan.is_idle() {
        a.poll_source_discovery();
        if Instant::now() >= end {
            return Err("Cancelled source scan did not drain".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    if !rejected
        || a.sources.inventory.is_some()
        || !matches!(a.sources.scan_status, ScanStatus::Cancelled)
    {
        return Err(
            "Cancelled source scan released its barrier or published stale inventory".into(),
        );
    }
    a.sources.inventory = Some(fixture()?);
    a.sources.scan_status = ScanStatus::Fixture;
    a.sources.scan_factory = old_factory;
    a.refresh_sources();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_discovery_localizes_state_and_preserves_provider_error() {
        assert_eq!(
            ScanStatus::Idle.caption(Language::En, true),
            "Select Find sensors to get device metadata."
        );
        assert_eq!(
            ScanStatus::Cancelled.caption(Language::Ru, true),
            "Поиск отменён."
        );
        let provider_error = "NVAPI: GPU «Тест», status -6";
        let failed = ScanStatus::Failed(provider_error.into());
        assert_eq!(
            failed.caption(Language::En, true),
            format!("Discovery failed: {provider_error}")
        );
        assert_eq!(
            failed.caption(Language::Ru, true),
            format!("Поиск не завершён: {provider_error}")
        );
    }
}
