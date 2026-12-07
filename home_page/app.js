/**
 * ============================================================================
 * FXLadder Studio (by pksofttech.org) — Official Landing Page Configuration
 * แก้ไขข้อมูลลิงก์ดาวน์โหลด, เลขพร้อมเพย์, รูป QR Code และลิงก์รับบริจาคได้ที่บล็อกนี้
 * ============================================================================
 */
const SITE_CONFIG = {
  version: "v0.4.0",
  githubRepoUrl: "https://github.com/pksofttech/FXLadder_Stdio",
  pksFactorySimUrl: "https://pksofttech.github.io/pks_factory_simulator/",
  releasesUrl: "#download",
  windowsDownloadUrl:
    "https://github.com/pksofttech/FXLadder_Stdio/releases/latest/download/fxladder-studio-v0.4.0-x86_64-pc-windows-msvc.zip",
  linuxDownloadUrl:
    "https://github.com/pksofttech/FXLadder_Stdio/releases/latest/download/fxladder-studio-v0.4.0-x86_64-unknown-linux-gnu.tar.gz",

  // ข้อมูลรับบริจาค / Support & Donate
  promptPayQrImage: "assets/promptpay-qr.svg",
  promptPayNameTh: "บรรณพต นุ่มนาค",
  promptPayNameEn: "บรรณพต นุ่มนาค",
  promptPayId: "3660600255351",
  githubSponsorsUrl: "https://github.com/sponsors/pksofttech",
  buyMeACoffeeUrl: "https://buymeacoffee.com/pksofttech",
  reportEmail: "pksofttech@gmail.com",

  // ข้อมูลระบบวิเคราะห์สถิติผู้เยี่ยมชม (Visitor & Download Analytics)
  counterNamespace: "pksofttech-fxladder-studio",
  githubApiRepo: "pksofttech/FXLadder_Stdio",
  googleAnalyticsId: "" // ใส่รหัส GA4 เช่น "G-XXXXXXXXXX" หากต้องการเชื่อมต่อ Google Analytics เพิ่มเติม
};

/**
 * Curated Theme Configurations & Dynamic SVG Palettes
 */
const THEME_CONFIG = {
  industrial: {
    swatch: "conic-gradient(#0f172a 0deg 140deg, #38bdf8 140deg 260deg, #22c55e 260deg 360deg)",
    shortTh: "Industrial",
    shortEn: "Industrial",
    footerLabel: "Industrial Dark UI",
    svg: {
      hot: "#22c55e",
      off: "#475569",
      accent: "#38bdf8",
      danger: "#ef4444",
      warn: "#f59e0b",
      l1: "#f59e0b",
      l2: "#64748b",
      coil: "#4ade80",
      subtext: "#94a3b8"
    }
  },
  light: {
    swatch: "conic-gradient(#f4f7fb 0deg 140deg, #0284c7 140deg 260deg, #15803d 260deg 360deg)",
    shortTh: "Light",
    shortEn: "Light",
    footerLabel: "Blueprint Light UI",
    svg: {
      hot: "#15803d",
      off: "#94a3b8",
      accent: "#0369a1",
      danger: "#dc2626",
      warn: "#b45309",
      l1: "#b45309",
      l2: "#475569",
      coil: "#15803d",
      subtext: "#475569"
    }
  },
  modern: {
    swatch: "conic-gradient(#1e2228 0deg 140deg, #60a5fa 140deg 260deg, #34d399 260deg 360deg)",
    shortTh: "Modern",
    shortEn: "Modern",
    footerLabel: "Modern Slate UI",
    svg: {
      hot: "#34d399",
      off: "#525b6b",
      accent: "#60a5fa",
      danger: "#f87171",
      warn: "#e6b450",
      l1: "#e6b450",
      l2: "#6b7280",
      coil: "#6ee7b7",
      subtext: "#98a2b0"
    }
  },
  hmi: {
    swatch: "conic-gradient(#0b0d12 0deg 140deg, #f97316 140deg 260deg, #38bdf8 260deg 360deg)",
    shortTh: "HMI Amber",
    shortEn: "HMI Amber",
    footerLabel: "Factory HMI Amber UI",
    svg: {
      hot: "#22c55e",
      off: "#475569",
      accent: "#fb923c",
      danger: "#ef4444",
      warn: "#fbbf24",
      l1: "#fbbf24",
      l2: "#64748b",
      coil: "#4ade80",
      subtext: "#98a1b2"
    }
  }
};

/**
 * Bilingual Dictionary (TH / EN)
 */
const I18N = {
  th: {
    nav_features: "ฟีเจอร์เด่น",
    nav_whatsnew: "ใหม่ใน v0.4.0",
    nav_getting_started: "เริ่มต้นใช้งาน",
    nav_hardware: "ฮาร์ดแวร์ FX3U",
    nav_examples: "ตัวอย่างวงจร",
    nav_roadmap: "แผนพัฒนา",
    nav_download: "ดาวน์โหลด",
    nav_report: "แจ้งปัญหา",
    nav_donate: "☕ สนับสนุนผู้พัฒนา",

    theme_menu_title: "🎨 ธีมแนะนำ (Recommended Themes)",
    theme_rec_badge: "★ แนะนำ",
    theme_industrial_name: "Industrial Dark",
    theme_industrial_desc: "OLED น้ำเงินเข้ม คอนทราสต์สูง (ค่าเริ่มต้น)",
    theme_light_name: "Blueprint Light",
    theme_light_desc: "โหมดสว่างสไตล์แบบพิมพ์เขียว PLC อ่านชัดกลางวัน",
    theme_modern_name: "Modern Slate",
    theme_modern_desc: "โทนกราไฟต์นุ่มนวล ถนอมสายตาสำหรับเขียนโปรแกรมยาวนาน",
    theme_hmi_name: "Factory HMI Amber",
    theme_hmi_desc: "จอควบคุม SCADA OLED โทนอำพัน-ส้มอุตสาหกรรม",

    hero_badge: "Mitsubishi FX3U / FX3U Clone Ladder IDE & PKS Factory Simulator Bridge",
    status_prerelease_short: "สถานะ: ปรับปรุงก่อนปล่อยออกอย่างเป็นทางการ",
    status_prerelease_tag: "PRE-RELEASE",
    status_prerelease_desc: "ปรับปรุงก่อนปล่อยออกอย่างเป็นทางการ — รุ่นทดสอบสำหรับตรวจสอบความเสถียรและฟีเจอร์ก่อนเปิดตัวเวอร์ชันสมบูรณ์",
    hero_title_1: "ออกแบบวงจร PLC Ladder",
    hero_title_2: "คอมไพล์ FX3U จำลอง และเชื่อมต่อ PKS Factory Simulator",
    hero_desc:
      "FXLadder Studio โดย pksofttech.org — ซอฟต์แวร์ออกแบบ คอมไพล์ และจำลองวงจร PLC Ladder Diagram และ Instruction List (.il) สำหรับบอร์ด Mitsubishi FX3U / FX3U Clone และ FX1N พัฒนาด้วย Rust ล้วน รองรับ 75 คำสั่ง FNC, FX Serial Online Monitor (9600–115200 7E1 ค่าเริ่มต้น 38400 + Multi-Baud Auto-Detect) และเชื่อมต่อ PKS Factory Simulator ผ่าน Modbus TCP ในตัว",
    btn_download_now: "⬇ ดาวน์โหลดฟรี (GitHub Releases)",
    btn_quickstart: "🚀 คู่มือเริ่มต้นใช้งาน",
    btn_support_dev: "💖 ร่วมบริจาคสนับสนุน",

    stat_1_val: "75 FNC",
    stat_1_lbl: "คำสั่งประยุกต์ FX3U ครบ 9 หมวด",
    stat_2_val: "FX3U Clone",
    stat_2_lbl: "รองรับ 14MT / 24MT / 40MT (0x805C)",
    stat_3_val: "PKS Factory Sim",
    stat_3_lbl: "Modbus TCP Client & Server ในตัว",

    sim_window_title: "FXLadder Studio — Live Interactive Preview (ลองคลิกปุ่มด้านล่าง!)",
    sim_comment: "// Network 01: วงจรควบคุมมอเตอร์ Start / Stop พร้อมหน้าสัมผัสค้างสถานะ (Self-Holding)",
    sim_hint: "💡 คลิกปุ่ม X0 (START) หรือ X1 (STOP) เพื่อทดลองจำลองกระแสไหลบนหน้าเว็บ:",

    feat_tag: "KEY CAPABILITIES",
    feat_title: "ครบเครื่องเรื่อง Mitsubishi FX3U / FX3U Clone ในโปรแกรมเดียว",
    feat_subtitle: "ออกแบบมาเพื่องานการเรียนการสอน PLC, การเชื่อมต่อบอร์ด FX3U-14MT / 24MT / 40MT และจำลองสายการผลิต 3 มิติร่วมกับ PKS Factory Simulator",

    f1_title: "Ladder Diagram & .il IDE (4 Schematic Styles)",
    f1_desc: "วาดวงจร Ladder ความเร็วสูงพร้อมแปลงไป-กลับ Instruction List (.il) รองรับ 4 สไตล์สัญลักษณ์ (IEC 61131-3, JIC / NEMA, European DIN / JIS, Push Button & Pilot Lamp), Multi-line Comments, Global Symbol Table และ 4 ธีม (Industrial Dark, Blueprint Light, Modern Slate, HMI Amber)",
    f2_title: "75 FX3U Applied Instructions (FNC)",
    f2_desc: "รองรับคำสั่งประยุกต์ FX3U ครบ 75 คำสั่งใน 9 หมวด ทั้ง Data Move & Block, Compare, Math, Bitwise & Rotate, FIFO/Shift, Program Flow, Motion/PWM (PLSY/PWM/DRVI), RTC (TRD/TWR) และ RS-485/Modbus/Inverter (ADPRW/RS/IVWR)",
    f3_title: "Real-Time Simulator & FX Online Monitor",
    f3_desc: "จำลองวงจรออฟไลน์พร้อมไฮไลต์กระแสไฟไหล (Run/Stop, Single Step) หรือเชื่อมต่อบอร์ด Mitsubishi FX3U / FX3U Clone และ FX1N ผ่านพอร์ต RS-232 / USB-to-RS232 (9600–115200 7E1 ค่าเริ่มต้น 38400 + Multi-Baud Auto-Detect) สำหรับ Download, Upload และ Online Monitor แบบเรียลไทม์",
    f4_title: "Pure Rust FX3U / FX3U Clone / FX1N Compiler & Decompiler",
    f4_desc: "คอมไพล์วงจรเป็น FX Machine Code (เริ่มที่ 0x805C สูงสุด 4,000 bytes) และดีคอมไพล์กลับเป็น Ladder แบบ Round-trip รองรับทั้ง FX3U (X0..X377, M0..M7679, T0..T511, D8000..D8511) และ FX1N (X0..X177, M0..M1535, T0..T255, D8000..D8255)",
    f5_title: "PKS Factory Simulator — Dual-Role Modbus TCP Bridge",
    f5_desc: "เขียนด้วย Pure std::net (Zero external dependencies) รองรับทั้ง Modbus TCP Client และ Modbus TCP Server (ค่าเริ่มต้น 127.0.0.1:1502) เชื่อมต่อ PKS Factory Simulator โดยตรงผ่าน X0..X27 (DI), Y0..Y17 (DO), D100.. (AI), D200.. (AO)",
    f5_link: "เปิด PKS Factory Simulator ↗",
    f6_title: "Safety-Checked Auto-Updater & Hardware Utilities",
    f6_desc: "ระบบอัปเดตอัตโนมัติพร้อม Safety Lock ป้องกันการอัปเดตระหว่าง Online Monitor, Simulation หรือเมื่อไฟล์ยังไม่บันทึก พร้อมเครื่องมือแก้ไข PLC Parameter Header (0x8000..0x805B) และซิงก์นาฬิกา RTC (D8013..D8019)",

    wn_tag: "WHAT'S NEW IN v0.4.0",
    wn_badge: "v0.4.0 PRE-RELEASE",
    wn_title: "มีอะไรใหม่ในเวอร์ชัน v0.4.0",
    wn_subtitle: "นำเข้าโปรเจกต์ GX Works2 (.gxw) และส่งออกรายงานวิศวกรรม HTML5/PDF, แผง Device Memory Batch Monitor + PLC Verify Diff + Global Symbol Table (CSV), แถบหัว Network สไตล์ TIA Portal พร้อม Ctrl+Drag Copy, Inline Compare และ Logic Analyzer Trigger",
    wn1_title: "GX Works2 (.gxw) Importer & HTML5/PDF Engineering Report",
    wn1_desc: "นำเข้าโปรเจกต์ Mitsubishi GX Works2 (.gxw OLE2 CFBF) เป็น Ladder Diagram โดยตรงแบบ Pure-Rust พร้อมส่งออกเอกสารวิศวกรรม HTML5 / Print-to-PDF ครบชุด (Executive Summary, Vector SVG Ladder, Global Symbol Table, Cross-Reference และ PLC Parameters)",
    wn2_title: "Device Memory Batch Monitor, PLC Verify & Symbol Table (CSV)",
    wn2_desc: "แผง Device Memory Batch Monitor 3 แท็บ (D Word Grid Dec/Hex/Bin/DINT32/ASCII, X/Y/M/S 8×8 Bit Matrix + Force ON/OFF, Modbus RTU ADPRW Slave Simulator), PLC Verify Diff ระดับ Bytecode/IL และ Global Symbol Table (Import/Export CSV)",
    wn3_title: "TIA Portal Network Header, Ctrl+Drag, Inline Compare & Triggers",
    wn3_desc: "แถบหัว Network ถาวรสไตล์ TIA Portal ไม่ทับชื่อ Coil, ลากคัดลอกด้วย Ctrl+Drag, วางคำสั่งแบบ Click-to-Place, รองรับ Inline Compare (LD=, LD>, OR<) และ Timing Chart Logic Analyzer พร้อม Trigger ขาขึ้น/ขาลง + CSV Export",
    ide_win_title: "FXLadder Studio v0.4.0 — Modern Dark Canvas & STRICT_EDITOR Preview",
    ide_btn_valid: "✔ Valid Rung",
    ide_btn_err: "⚠ Trigger Strict Error",
    ide_diag_hdr: "🛡️ STRICT_EDITOR Validator",

    start_tag: "GETTING STARTED",
    start_title: "เริ่มต้นใช้งาน FXLadder Studio ใน 4 ขั้นตอน",
    start_subtitle: "เปิดโปรแกรมพร้อมเขียนวงจร FX3U / FX3U Clone ทดสอบด้วย Simulator หรือเชื่อมต่อ PKS Factory Simulator และบอร์ด PLC จริงได้ทันที",

    s1_title: "ดาวน์โหลดและเปิดโปรแกรม",
    s1_desc: "ดาวน์โหลดไฟล์สำหรับ Windows หรือ Linux จากหน้า GitHub Releases แตกไฟล์แล้วเปิดโปรแกรม fxladder-studio ได้ทันทีโดยไม่ต้องติดตั้งไลบรารีเสริม",
    s1_box: "เปิดโปรแกรมปุ๊บ → เข้าสู่หน้า New Ladder พร้อมใช้งานทันที หรือเลือกเมนู Examples เพื่อเปิดตัวอย่างวงจรมาตรฐานครบ 14 โปรเจกต์",

    s2_title: "วางอุปกรณ์และกำหนด FX3U Address",
    s2_desc: "เลือก Contact (NO/NC/↑/↓), Coil (OUT/SET/RST), Timer (T0..T255), Counter (C0..C199) หรือคำสั่ง FNC ทั้ง 75 คำสั่ง แล้วกำหนด Address (X0, Y0, M0, D0) และชื่อ Symbol",
    s2_box: "คีย์ลัด: P = ต่อขนาน (Parallel) | S = ต่ออนุกรม (Series) | Enter = ตั้งค่าอุปกรณ์ | เลือกสไตล์วงจรได้ 4 รูปแบบ",

    s3_title: "จำลองการทำงาน & เชื่อมต่อ PKS Factory Simulator",
    s3_desc: "กด ▶ Run (F5) เพื่อทดสอบใน Offline Simulator คลิกสลับสถานะ X0..X27 ได้ทันที หรือเปิด Modbus TCP Bridge (127.0.0.1:1502) เพื่อควบคุมฉากจำลองโรงงานใน PKS Factory Simulator แบบเรียลไทม์",
    s3_box: "คีย์ลัดจำลอง: F5 = Run / Stop | Shift+F5 = Reset | F6 = Single Step | Modbus TCP Port 1502",

    s4_title: "ดาวน์โหลดลงบอร์ด FX3U / FX3U Clone",
    s4_desc: "เชื่อมต่อบอร์ด Mitsubishi FX3U / FX3U Clone หรือ FX1N ผ่านสาย RS-232 / USB-to-RS232 (9600–115200 7E1 ค่าเริ่มต้น 38400 + Multi-Baud Auto-Detect) กด Write to PLC เพื่อส่ง Machine Code (0x805C) หรือ Read from PLC เพื่อดีคอมไพล์กลับเป็น Ladder",
    s4_box: "รองรับ Online Monitor สดๆ พร้อมเครื่องมือ PLC Parameter Header Editor (0x8000..0x805B) และ RTC Sync",

    hw_tag: "HARDWARE & MEMORY MAP",
    hw_title: "ตาราง Device Map และบอร์ดที่รองรับ (Mitsubishi FX3U / FX3U Clone)",
    hw_subtitle: "แผนผังหน่วยความจำมาตรฐาน Mitsubishi FX3U-14MT / 24MT / 40MT, พารามิเตอร์พอร์ต RS-232 / RS-485 และพอร์ต Modbus TCP สำหรับ PKS Factory Simulator",
    hw_tab_map: "📊 FX3U Device & Memory Map",
    hw_tab_config: "🔧 FX3U Clone Models & Serial Profile",
    hw_tab_wiring: "🔌 FX3U 24VDC & RS-485 Wiring",
    th_region: "หมวดหมู่ (Region)",
    th_iec: "FX3U Device",
    th_alias: "ขอบเขต / แอดเดรส",
    th_pin: "Hardware / PKS Factory Sim Map",
    th_desc: "รายละเอียดการใช้งาน",
    hw_r1_desc: "อินพุตดิจิทัล 24VDC มาตรฐาน FX3U / FX3U Clone (รองรับสวิตช์และเซนเซอร์ NPN/PNP)",
    hw_r2_desc: "เอาต์พุตดิจิทัลมาตรฐาน FX3U-14MT/24MT/40MT สำหรับขับคอนแทคเตอร์ รีเลย์ และโซลินอยด์",
    hw_r3_desc: "รีเลย์ช่วยภายในทั่วไปสำหรับเงื่อนไขลอจิกและสถานะการทำงาน",
    hw_r4_desc: "รีเลย์ระบบพิเศษ เช่น Always ON, พัลส์นาฬิกา, ธง Modbus/RS-485 (M8029, M8122, M8123)",
    hw_r5_desc: "ไทเมอร์ฐานเวลา 100ms สำหรับงานหน่วงเวลา สตาร์ทมอเตอร์ และควบคุมจังหวะ",
    hw_r6_desc: "เคาน์เตอร์นับขึ้น 16-bit พร้อมคำสั่งรีเซ็ตด้วย RST",
    hw_r7_desc: "รีจิสเตอร์ข้อมูลสำหรับคำนวณ เปรียบเทียบ คำสั่ง FNC และแมป Analog I/O กับ PKS Factory Simulator",
    hw_r8_desc: "รีจิสเตอร์ระบบ D8000..D8511 พร้อม Auto PLC Tags, นาฬิกาเวลาจริง RTC (D8013..D8019) และการตั้งค่าพอร์ต RS-485 (D8120 / D8400)",
    hw_r_prog_desc: "พื้นที่เก็บ FX Machine Code (สูงสุด 4 KB) และตารางพารามิเตอร์ PLC ที่แก้ไขได้จาก IDE",
    hw_r9_desc: "พอร์ตโปรแกรม RS-232 / USB-to-RS232 (Download/Upload/Monitor) และสะพานเชื่อมต่อ PKS Factory Simulator",

    iocfg_win_title: "🔧 FX3U / FX3U Clone Board Profiles & Serial Parameters — รุ่นบอร์ดที่รองรับและค่าพอร์ตสื่อสาร",
    iocfg_heading: "🔧 Mitsubishi FX3U / FX3U Clone Supported Profiles (14MT / 24MT / 40MT)",
    iocfg_btn_read: "📥 Read PLC Header (0x8000)",
    iocfg_btn_apply: "🕒 Sync PLC RTC (D8013..D8019)",
    iocfg_btn_reset: "↺ Reset View",
    iocfg_rs485_title: "🏭 PKS Factory Simulator Bridge:",
    iocfg_toast_ready: "✔ พร้อมเชื่อมต่อบอร์ด Mitsubishi FX3U / FX3U Clone (RS-232 38400 7E1)",

    wire_1_tag: "01 / FX3U DIGITAL INPUTS (X0..X27)",
    wire_1_title: "การต่ออินพุต 24VDC แบบ Sink / Source (S/S + X0..X27)",
    wire_1_desc: "บอร์ด FX3U / FX3U Clone รับสัญญาณอินพุต 24VDC แยกกราวด์ด้วย Optocoupler ในตัว รองรับทั้งสวิตช์กดและเซนเซอร์ NPN / PNP โดยเชื่อมต่อขั้ว S/S กับ 24V+ (Sink/NPN) หรือ 0V (Source/PNP)",
    wire_2_tag: "02 / FX3U DIGITAL OUTPUTS (Y0..Y17)",
    wire_2_title: "การต่อเอาต์พุต Relay (MR) และ Transistor (MT 24VDC)",
    wire_2_desc: "รุ่น Relay (MR) รองรับโหลด 24VDC / 220VAC ผ่านขั้ว COM และรุ่น Transistor (MT) รองรับโหลด 24VDC ความเร็วสูง (PWM / PLSY) สำหรับขับคอนแทคเตอร์ โซลินอยด์วาล์ว และหลอดไฟแสดงสถานะ",
    wire_3_tag: "03 / RS-485 MODBUS RTU (A+ / B-)",
    wire_3_title: "การต่อพอร์ต RS-485 บนบอร์ด FX3U / FX1N (D8120 / D8400, ADPRW, RS)",
    wire_3_desc: "บอร์ด FX3U / FX3U Clone และ FX1N มีพอร์ต RS-485 (A+ / B-) ตั้งค่าพารามิเตอร์สื่อสารผ่าน D8120 / D8400 และสั่งงานด้วยคำสั่ง ADPRW หรือ RS เพื่อเชื่อมต่ออินเวอร์เตอร์ (VFD), มิเตอร์ไฟฟ้า และเซนเซอร์อุตสาหกรรม",

    ex_tag: "BUNDLED FX3U EXAMPLES",
    ex_title: "ตัวอย่างวงจรมาตรฐานพร้อมใช้งาน 14 โปรเจกต์",
    ex_subtitle: "คลิกเลือกดูโค้ด Instruction List (.il) ตัวอย่างจริงที่มาพร้อมกับโปรแกรมในโฟลเดอร์ example/ สามารถคัดลอกหรือเปิดจำลองการทำงานร่วมกับ PKS Factory Simulator ได้ทันที",
    ex_tab_0: "01 • Motor Start/Stop",
    ex_tab_1: "02 • Star-Delta Timer",
    ex_tab_2: "09 • FX3U Modbus RS-485",
    ex_tab_3: "17 • PKS Factory Simulator (From A to B)",
    btn_open_pks_sim: "🏭 PKS Factory Simulator ↗",
    btn_copy_il: "📋 คัดลอกโค้ด .il",

    rm_tag: "DEVELOPMENT ROADMAP",
    rm_title: "แผนการพัฒนาสู่การปล่อยเวอร์ชันทางการ",
    rm_subtitle: "ติดตามความคืบหน้าของการพัฒนา FXLadder Studio ตั้งแต่รุ่นทดสอบ (Pre-Release) ไปจนถึงการเปิดตัวเวอร์ชันสมบูรณ์",
    rm_p1_badge: "✔ เสร็จสมบูรณ์ (Completed)",
    rm_p1_title: "Core Ladder IDE, .il Engine & FX3U Compiler",
    rm_p1_l1: "ตัววาดวงจร Ladder Diagram พร้อมแปลงโค้ด .il สองทิศทาง & Offline Simulator",
    rm_p1_l2: "Pure Rust FX3U / FX3U Clone Compiler & Decompiler (0x805C)",
    rm_p1_l3: "เชื่อมต่อ FX Serial RS-232 (38400 7E1) สำหรับ Download, Upload และ Online Monitor",
    rm_p2_badge: "🚧 กำลังดำเนินการ (v0.4.0 Pre-Release)",
    rm_p2_title: "GX Works2 (.gxw), Batch Monitor, PLC Verify & TIA-Style Canvas",
    rm_p2_l1: "นำเข้าโปรเจกต์ GX Works2 (.gxw) แบบ Pure-Rust พร้อมส่งออกรายงานวิศวกรรม HTML5 / Print-to-PDF ครบชุด",
    rm_p2_l2: "Device Memory Batch Monitor 3 แท็บ, PLC Verify Diff (Bytecode/IL), Global Symbol Table (CSV) & Timing Chart Triggers",
    rm_p2_l3: "แถบหัว Network สไตล์ TIA Portal, Ctrl+Drag Copy, Armed Click-to-Place, Inline Compare & Factory I/O Modbus TCP Bridge",
    rm_p3_badge: "🎯 เป้าหมายถัดไป (Official Release)",
    rm_p3_title: "Official Public Release & Expanded FX3U Profiles",
    rm_p3_l1: "เปิดตัวเวอร์ชันทางการ (v1.0.0) พร้อมระบบอัปเดตออนไลน์ Safety-Checked เต็มรูปแบบ",
    rm_p3_l2: "เพิ่มไลบรารีตัวอย่าง PKS Factory Simulator และชุดทดสอบ Hardware-in-the-Loop",
    rm_p3_l3: "ขยายการรองรับโปรไฟล์บอร์ด FX3U Clone รุ่นย่อยและอุปกรณ์สื่อสาร RS-485/Modbus เพิ่มเติม",

    sha_title: "🔐 SHA-256 Checksums (ตรวจสอบความถูกต้องของไฟล์)",
    sha_desc: "คุณสามารถตรวจสอบค่า SHA-256 ของไฟล์ที่ดาวน์โหลดจาก GitHub Releases ได้ดังนี้:",
    faq_title: "💡 คำแนะนำการเปิดใช้งานครั้งแรก (First-Run Tips)",
    faq_win_q: "🪟 สำหรับ Windows (SmartScreen):",
    faq_win_a: "หาก Windows แจ้งเตือนไฟล์ใหม่ ให้คลิกปุ่ม More info แล้วกด Run anyway เพื่อเปิดโปรแกรมได้ทันที",
    faq_lin_q: "🐧 สำหรับ Linux (สิทธิ์การรัน & พอร์ต USB-to-RS232):",
    faq_lin_a: "เปิดสิทธิ์รันไฟล์และสิทธิ์เข้าถึงพอร์ต /dev/ttyUSB0 / /dev/ttyACM0 ด้วยคำสั่ง:",

    dl_tag: "DOWNLOAD RELEASES",
    dl_title: "ดาวน์โหลด FXLadder Studio",
    dl_subtitle: "ฟรีและโอเพนซอร์ส (MIT OR Apache-2.0) — ดาวน์โหลดเวอร์ชันล่าสุดสำหรับ Windows และ Linux ได้โดยตรงจาก GitHub Releases",
    an_views_lbl: "👁️ ยอดเข้าชมเว็บไซต์ (Page Views)",
    an_dl_lbl: "⬇️ ยอดดาวน์โหลดรวม (Total Downloads)",
    an_stars_lbl: "⭐ ดาวบน GitHub (GitHub Stars)",
    an_env_lbl: "💻 ระบบที่ตรวจพบ (Detected OS)",
    footer_views_lbl: "ผู้เข้าชม:",
    dl_win_sub: "สำหรับ Windows 10 / 11 (64-bit)",
    dl_win_l1: "ไฟล์โปรแกรมพร้อมรัน (fxladder-studio.exe)",
    dl_win_l2: "รองรับบอร์ด FX3U / FX3U Clone & PKS Factory Simulator Bridge",
    dl_win_l3: "รวมตัวอย่างวงจร Ladder (.il) มาตรฐานครบ 14 โปรเจกต์",
    dl_win_btn: "⬇ ดาวน์โหลดสำหรับ Windows",

    dl_lin_sub: "สำหรับ Ubuntu 22.04+ / Debian 12+ / Arch / Fedora (x86_64, GLIBC 2.35+)",
    dl_lin_l1: "ไบนารีเนทีฟความเร็วสูง (Rust + egui 0.37)",
    dl_lin_l2: "รองรับสาย USB-to-RS232 (/dev/ttyUSB*, /dev/ttyACM*) อัตโนมัติ",
    dl_lin_l3: "รวมตัวอย่างวงจร Ladder (.il) มาตรฐานครบ 14 โปรเจกต์",
    dl_lin_btn: "⬇ ดาวน์โหลดสำหรับ Linux",

    don_tag: "SUPPORT & DONATE",
    don_title: "ร่วมสนับสนุนการพัฒนา FXLadder Studio",
    don_subtitle: "หากโปรแกรม FXLadder Studio ช่วยให้งานของคุณง่ายขึ้น หรือเป็นประโยชน์ต่อการเรียนรู้ คุณสามารถร่วมบริจาคสนับสนุนทีมผู้พัฒนา (pksofttech.org) เพื่อเป็นกำลังใจในการพัฒนาฟีเจอร์ใหม่ๆ ต่อไปได้ครับ",
    qr_scan_label: "สแกน QR Code ด้วยแอปธนาคาร (PromptPay / พร้อมเพย์)",
    qr_zoom_hint: "🔍 คลิกที่รูป QR เพื่อขยายใหญ่",
    btn_copy_id: "คัดลอก",
    btn_copied: "✔ คัดลอกแล้ว!",
    don_pp_title: "🇹🇭 โอนผ่านพร้อมเพย์ / ธนาคารในไทย (PromptPay)",
    don_pp_desc: "สแกน QR Code ด้านซ้ายด้วยแอปพลิเคชันธนาคารใดก็ได้ หรือคัดลอกหมายเลขพร้อมเพย์เพื่อโอนสนับสนุนได้โดยตรง ไม่มีค่าธรรมเนียม",
    don_gh_title: "💜 GitHub Sponsors & กดดาวโปรเจกต์",
    don_gh_desc: "ร่วมเป็นผู้สนับสนุนรายเดือนหรือรายครั้งผ่าน GitHub Sponsors หรือช่วยกด ⭐ Star ให้โปรเจกต์บน GitHub",
    don_gh_btn: "💜 GitHub Sponsors",
    don_star_btn: "⭐ Star on GitHub",
    don_bmc_title: "☕ Buy Me a Coffee",
    don_bmc_desc: "เลี้ยงกาแฟทีมผู้พัฒนาเพื่อเป็นกำลังใจในการพัฒนาฟีเจอร์ใหม่ๆ ผ่านทาง Buy Me a Coffee ได้อย่างสะดวกและปลอดภัย",
    don_bmc_btn: "☕ Buy Me a Coffee",

    rep_tag: "BUG REPORT & FEEDBACK",
    rep_title: "แจ้งปัญหาการใช้งาน & รายงานข้อผิดพลาดของระบบ",
    rep_subtitle: "เนื่องจากปัจจุบันอยู่ในช่วงปรับปรุงก่อนปล่อยอย่างเป็นทางการ (Pre-Release) หากคุณพบข้อผิดพลาด (Bug), ปัญหาการจำลองวงจร หรือมีข้อเสนอแนะ สามารถส่งรายงานถึงทีมพัฒนาได้โดยตรงครับ",
    rep_direct_tag: "DIRECT DEVELOPER CONTACT",
    rep_card_title: "ส่งรายงานผ่านอีเมลถึงทีมพัฒนา",
    rep_card_desc: "คลิกปุ่มด้านล่างเพื่อเปิดโปรแกรมส่งอีเมลพร้อมแบบฟอร์มแจ้งปัญหาอัตโนมัติ หรือคัดลอกที่อยู่อีเมลเพื่อส่งไฟล์วงจร (.il) และภาพหน้าจอประกอบ",
    btn_copy_email: "คัดลอกอีเมล",
    rep_btn_email: "✉️ ส่งอีเมลแจ้งปัญหา (pksofttech@gmail.com)",
    rep_btn_gh: "🐞 แจ้งผ่าน GitHub Issues",
    rep_tips_title: "📋 ข้อมูลที่แนะนำให้แนบมาพร้อมรายงาน",
    rep_tip_1: "ระบบปฏิบัติการที่ใช้งาน (เช่น Windows 10/11 หรือ Ubuntu/Arch Linux)",
    rep_tip_2: "ลำดับขั้นตอนที่ทำให้เกิดปัญหา หรือแนบไฟล์โปรเจกต์วงจร (.il) ที่พบอาการ",
    rep_tip_3: "ภาพถ่ายหน้าจอ (Screenshot) หรือข้อความแจ้งเตือนที่แสดงบนโปรแกรม",
    rep_tip_4: "ข้อมูลบอร์ด PLC (FX3U-14MT / 24MT / 40MT) หรือการตั้งค่า PKS Factory Simulator Modbus TCP",

    footer_copy: "พัฒนาโดย pksofttech.org • Mitsubishi FX3U / FX3U Clone Ladder IDE, Simulator & PKS Factory Simulator Bridge",
    modal_close: "ปิดหน้าต่าง (Close)"
  },

  en: {
    nav_features: "Features",
    nav_whatsnew: "What's New",
    nav_getting_started: "Getting Started",
    nav_hardware: "FX3U Hardware",
    nav_examples: "Examples",
    nav_roadmap: "Roadmap",
    nav_download: "Download",
    nav_report: "Report Issue",
    nav_donate: "☕ Donate / Support",

    theme_menu_title: "🎨 Recommended Themes",
    theme_rec_badge: "★ Recommended",
    theme_industrial_name: "Industrial Dark",
    theme_industrial_desc: "Deep OLED navy with high-contrast electric cyan (Default)",
    theme_light_name: "Blueprint Light",
    theme_light_desc: "Crisp daylight PLC blueprint palette for bright environments",
    theme_modern_name: "Modern Slate",
    theme_modern_desc: "Soft graphite charcoal tailored for long engineering sessions",
    theme_hmi_name: "Factory HMI Amber",
    theme_hmi_desc: "High-contrast SCADA OLED with industrial amber-orange accents",

    hero_badge: "Mitsubishi FX3U / FX3U Clone Ladder IDE & PKS Factory Simulator Bridge",
    status_prerelease_short: "Status: Refining before official release",
    status_prerelease_tag: "PRE-RELEASE",
    status_prerelease_desc: "Under final refinement before official release — Pre-release build for stability & feature verification.",
    hero_title_1: "Mitsubishi FX3U / FX3U Clone",
    hero_title_2: "Ladder IDE, Simulator & PKS Factory Simulator Bridge",
    hero_desc:
      "FXLadder Studio by pksofttech.org — Fast, modern Mitsubishi FX3U / FX3U Clone & FX1N Ladder Logic & Instruction List (.il) IDE, Pure-Rust Compiler & Decompiler (75 FNC), Real-Time Simulator, FX Serial Online Monitor (9600–115200 7E1, default 38400 + Multi-Baud Auto-Detect), and Dual-Role PKS Factory Simulator Modbus TCP Bridge.",
    btn_download_now: "⬇ Free Download (GitHub Releases)",
    btn_quickstart: "🚀 Getting Started Guide",
    btn_support_dev: "💖 Support the Developer",

    stat_1_val: "75 FNC",
    stat_1_lbl: "FX3U Applied Instructions (9 Categories)",
    stat_2_val: "FX3U Clone",
    stat_2_lbl: "14MT / 24MT / 40MT Support (0x805C)",
    stat_3_val: "PKS Factory Sim",
    stat_3_lbl: "Built-in Dual-Role Modbus TCP Bridge",

    sim_window_title: "FXLadder Studio — Live Interactive Preview (Click buttons below!)",
    sim_comment: "// Network 01: Motor Start / Stop Control with Self-Holding Seal-in Contact",
    sim_hint: "💡 Click X0 (START) or X1 (STOP) below to test live power flow in your browser:",

    feat_tag: "KEY CAPABILITIES",
    feat_title: "Complete Mitsubishi FX3U / FX3U Clone Tooling in One Native App",
    feat_subtitle: "Built for PLC education, FX3U-14MT / 24MT / 40MT industrial boards, and 3D plant simulation with PKS Factory Simulator.",

    f1_title: "Ladder Diagram & .il IDE (4 Schematic Styles)",
    f1_desc: "Fast CAD-grade Ladder editor with bidirectional .il conversion, 4 schematic styles (IEC 61131-3, JIC / NEMA, European DIN / JIS, Push Button & Pilot Lamp), multi-line comments, Global Symbol Table, and 4 curated themes (Industrial Dark, Blueprint Light, Modern Slate, HMI Amber).",
    f2_title: "75 FX3U Applied Instructions (FNC)",
    f2_desc: "Full support for 75 FX3U applied instructions across 9 categories: Data Move & Block, Compare, Arithmetic/Math, Bitwise & Rotate, FIFO/Shift, Program Flow, Motion/PWM (PLSY/PWM/DRVI), RTC (TRD/TWR), and RS-485/Modbus/Inverter (ADPRW/RS/IVWR).",
    f3_title: "Real-Time Simulator & FX Online Monitor",
    f3_desc: "Test logic offline with live power-flow highlighting (Run/Stop, Single Step) or connect to Mitsubishi FX3U / FX3U Clone & FX1N boards over RS-232 / USB-to-RS232 (9600–115200 7E1, default 38400 + Multi-Baud Auto-Detect) for Download, Upload, and live Online Monitor.",
    f4_title: "Pure Rust FX3U / FX3U Clone / FX1N Compiler & Decompiler",
    f4_desc: "Compiles ladder diagrams to FX Machine Code (0x805C, up to 4,000 bytes) and decompiles PLC memory back round-trip, supporting both FX3U (X0..X377, M0..M7679, T0..T511, D8000..D8511) and FX1N (X0..X177, M0..M1535, T0..T255, D8000..D8255).",
    f5_title: "PKS Factory Simulator — Dual-Role Modbus TCP Bridge",
    f5_desc: "Written in pure std::net (zero external dependencies), supporting both Modbus TCP Client and Server modes (default 127.0.0.1:1502) mapped directly to PKS Factory Simulator via X0..X27 (DI), Y0..Y17 (DO), D100.. (AI), and D200.. (AO).",
    f5_link: "Open PKS Factory Simulator ↗",
    f6_title: "Safety-Checked Auto-Updater & Hardware Utilities",
    f6_desc: "Built-in updater with Safety Lock preventing updates during Online Monitor, Simulation, or unsaved edits, plus PLC Parameter Header Editor (0x8000..0x805B) and Real-Time Clock Sync (D8013..D8019).",

    wn_tag: "WHAT'S NEW IN v0.4.0",
    wn_badge: "v0.4.0 PRE-RELEASE",
    wn_title: "What's New in v0.4.0",
    wn_subtitle: "Pure-Rust GX Works2 (.gxw) Importer & HTML5/PDF Engineering Report Export, 3-Tab Device Memory Batch Monitor + PLC Verify Diff + Global Symbol Table (CSV), TIA Portal-Style Network Header with Ctrl+Drag Copy, Inline Compare & Logic Analyzer Triggers.",
    wn1_title: "GX Works2 (.gxw) Importer & HTML5/PDF Engineering Report",
    wn1_desc: "Import Mitsubishi GX Works2 (.gxw OLE2 CFBF) projects directly to Ladder Diagram in pure Rust, and export complete HTML5 / Print-to-PDF engineering reports (Executive Summary, Vector SVG Ladder, Global Symbol Table, Cross-Reference & PLC Parameters).",
    wn2_title: "Device Memory Batch Monitor, PLC Verify & Symbol Table (CSV)",
    wn2_desc: "3-tab Device Memory Batch Monitor (D Word Grid Dec/Hex/Bin/DINT32/ASCII, X/Y/M/S 8×8 Bit Matrix + Force ON/OFF, Modbus RTU ADPRW Slave Simulator), Bytecode/IL PLC Verify Diff, and RFC 4180 CSV Global Symbol Table Manager.",
    wn3_title: "TIA Portal Network Header, Ctrl+Drag, Inline Compare & Triggers",
    wn3_desc: "Permanent TIA Portal-style Network Header that never overlaps coil labels, Ctrl+Drag copy, armed Click-to-Place, live Cross-Reference highlight, Inline Compare (LD=, LD>, OR<), and Logic Analyzer Rising/Falling Edge Triggers + CSV Export.",
    ide_win_title: "FXLadder Studio v0.4.0 — Modern Dark Canvas & STRICT_EDITOR Preview",
    ide_btn_valid: "✔ Valid Rung",
    ide_btn_err: "⚠ Trigger Strict Error",
    ide_diag_hdr: "🛡️ STRICT_EDITOR Validator",

    start_tag: "GETTING STARTED",
    start_title: "Get Started with FXLadder Studio in 4 Simple Steps",
    start_subtitle: "Launch FXLadder Studio to build FX3U / FX3U Clone circuits, simulate offline, drive PKS Factory Simulator, or connect to real PLC hardware.",

    s1_title: "Download & Launch",
    s1_desc: "Download the latest Windows or Linux archive from GitHub Releases, extract it, and run fxladder-studio — no external runtime dependencies required.",
    s1_box: "Starts directly with a clean New Ladder workspace, or browse 14 ready-to-run .il examples under the Examples menu.",

    s2_title: "Place Elements & Assign FX3U Addresses",
    s2_desc: "Pick Contacts (NO/NC/↑/↓), Coils (OUT/SET/RST), Timers (T0..T255), Counters (C0..C199), or any of 75 FNC instructions and assign FX addresses (X0, Y0, M0, D0) and Symbols.",
    s2_box: "Shortcuts: P = Parallel Branch | S = Series Element | Enter = Edit Selected | Switch across 4 Schematic Styles",

    s3_title: "Simulate & Connect PKS Factory Simulator",
    s3_desc: "Press ▶ Run (F5) to test in the Offline Simulator and toggle X0..X27 live, or enable the Modbus TCP Bridge (127.0.0.1:1502) to control PKS Factory Simulator scenes in real time.",
    s3_box: "Sim Shortcuts: F5 = Run / Stop | Shift+F5 = Reset | F6 = Single Step | Modbus TCP Port 1502",

    s4_title: "Download to FX3U / FX3U Clone Board",
    s4_desc: "Connect Mitsubishi FX3U / FX3U Clone or FX1N over RS-232 / USB-to-RS232 (9600–115200 7E1, default 38400 + Multi-Baud Auto-Detect). Click Write to PLC to flash FX Machine Code (0x805C) or Read from PLC to decompile back to Ladder.",
    s4_box: "Includes live Online Monitor, PLC Parameter Header Editor (0x8000..0x805B), and Real-Time Clock Sync.",

    hw_tag: "HARDWARE & MEMORY MAP",
    hw_title: "FX3U Device Map & Supported FX3U Clone Boards",
    hw_subtitle: "Standard Mitsubishi FX3U-14MT / 24MT / 40MT memory architecture, RS-232 / RS-485 serial parameters, and PKS Factory Simulator Modbus TCP bridge endpoints.",
    hw_tab_map: "📊 FX3U Device & Memory Map",
    hw_tab_config: "🔧 FX3U Clone Models & Serial Profile",
    hw_tab_wiring: "🔌 FX3U 24VDC & RS-485 Wiring",
    th_region: "Region",
    th_iec: "FX3U Device",
    th_alias: "Range / Address",
    th_pin: "Hardware / PKS Factory Sim Map",
    th_desc: "Description",
    hw_r1_desc: "Standard 24VDC octal digital inputs on FX3U / FX3U Clone (supports switches and NPN/PNP sensors)",
    hw_r2_desc: "Standard FX3U-14MT/24MT/40MT octal digital outputs driving contactors, relays, and solenoids",
    hw_r3_desc: "General-purpose internal auxiliary bit relays for ladder logic states",
    hw_r4_desc: "Special system flags: Always ON (M8000), First Scan (M8002), 1s Clock (M8013), Modbus/RS-485 flags (M8029/M8122/M8123)",
    hw_r5_desc: "100ms base timers for motor sequencing, delays, and timing control",
    hw_r6_desc: "16-bit up counters with RST reset instruction support",
    hw_r7_desc: "Data registers for math, comparisons, FNC blocks, and PKS Factory Simulator analog mapping",
    hw_r8_desc: "System registers (D8000..D8511) with Auto PLC Tags, Real-Time Clock (D8013..D8019), and RS-485 setup (D8120 / D8400)",
    hw_r_prog_desc: "FX Machine Code storage (up to 4 KB) and editable PLC parameter header block",
    hw_r9_desc: "RS-232 / USB-to-RS232 programming port (Download/Upload/Monitor) and PKS Factory Simulator Modbus TCP bridge",

    iocfg_win_title: "🔧 FX3U / FX3U Clone Board Profiles & Serial Parameters — Supported Models & Port Config",
    iocfg_heading: "🔧 Mitsubishi FX3U / FX3U Clone Supported Profiles (14MT / 24MT / 40MT)",
    iocfg_btn_read: "📥 Read PLC Header (0x8000)",
    iocfg_btn_apply: "🕒 Sync PLC RTC (D8013..D8019)",
    iocfg_btn_reset: "↺ Reset View",
    iocfg_rs485_title: "🏭 PKS Factory Simulator Bridge:",
    iocfg_toast_ready: "✔ Ready to connect Mitsubishi FX3U / FX3U Clone (RS-232 38400 7E1)",

    wire_1_tag: "01 / FX3U DIGITAL INPUTS (X0..X27)",
    wire_1_title: "24VDC Sink / Source Digital Inputs (S/S + X0..X27)",
    wire_1_desc: "FX3U / FX3U Clone boards feature built-in opto-isolated 24VDC inputs supporting pushbuttons and NPN/PNP sensors. Tie S/S to 24V+ (Sink/NPN) or 0V (Source/PNP).",
    wire_2_tag: "02 / FX3U DIGITAL OUTPUTS (Y0..Y17)",
    wire_2_title: "Relay (MR) & Transistor (MT 24VDC) Outputs",
    wire_2_desc: "Relay (MR) models switch 24VDC / 220VAC loads via COM terminals, while Transistor (MT) models provide fast 24VDC outputs (PWM / PLSY) for contactors, valves, and lamps.",
    wire_3_tag: "03 / RS-485 MODBUS RTU (A+ / B-)",
    wire_3_title: "Built-in RS-485 Port on FX3U / FX1N (D8120 / D8400, ADPRW, RS)",
    wire_3_desc: "FX3U / FX3U Clone and FX1N boards include an onboard RS-485 (A+ / B-) port configured via D8120 / D8400 and controlled with ADPRW or RS instructions for VFD inverters, power meters, and sensors.",

    ex_tag: "BUNDLED FX3U EXAMPLES",
    ex_title: "14 Ready-to-Run FX3U / FX1N Ladder Examples",
    ex_subtitle: "Click any tab below to inspect real Instruction List (.il) programs bundled in the example/ directory and run them with PKS Factory Simulator.",
    ex_tab_0: "01 • Motor Start/Stop",
    ex_tab_1: "02 • Star-Delta Timer",
    ex_tab_2: "09 • FX3U Modbus RS-485",
    ex_tab_3: "17 • PKS Factory Simulator (From A to B)",
    btn_open_pks_sim: "🏭 PKS Factory Simulator ↗",
    btn_copy_il: "📋 Copy .il Code",

    rm_tag: "DEVELOPMENT ROADMAP",
    rm_title: "Roadmap to Official Release",
    rm_subtitle: "Track FXLadder Studio's progress from the current pre-release refinement phase to the official public launch.",
    rm_p1_badge: "✔ Completed",
    rm_p1_title: "Core Ladder IDE, .il Engine & FX3U Compiler",
    rm_p1_l1: "Bidirectional Ladder Diagram, .il editor & real-time Offline Simulator",
    rm_p1_l2: "Pure-Rust FX3U / FX3U Clone Compiler & Decompiler (0x805C)",
    rm_p1_l3: "FX Serial RS-232 (38400 7E1) Download, Upload & live Online Monitor",
    rm_p2_badge: "🚧 In Progress (v0.4.0 Pre-Release)",
    rm_p2_title: "GX Works2 (.gxw), Batch Monitor, PLC Verify & TIA-Style Canvas",
    rm_p2_l1: "Pure-Rust GX Works2 (.gxw) Importer & full HTML5 / Print-to-PDF Engineering Report Exporter",
    rm_p2_l2: "3-Tab Device Memory Batch Monitor, Bytecode/IL PLC Verify Diff, CSV Symbol Table & Logic Analyzer Triggers",
    rm_p2_l3: "TIA Portal-Style Network Header, Ctrl+Drag Copy, Armed Click-to-Place, Inline Compare & Factory I/O Modbus TCP Bridge",
    rm_p3_badge: "🎯 Upcoming (Official Release)",
    rm_p3_title: "Official Public Release & Expanded FX3U Profiles",
    rm_p3_l1: "Official v1.0.0 stable release with full Safety-Checked online auto-updater",
    rm_p3_l2: "Expanded PKS Factory Simulator scene templates & hardware-in-the-loop test suites",
    rm_p3_l3: "Additional FX3U Clone hardware profiles & RS-485/Modbus device presets",

    sha_title: "🔐 SHA-256 Checksums (Verify Integrity)",
    sha_desc: "Verify your downloaded release packages using these SHA-256 hashes from GitHub Releases:",
    faq_title: "💡 First-Run Quick Tips",
    faq_win_q: "🪟 Windows SmartScreen Notice:",
    faq_win_a: "If Windows SmartScreen prompts on first launch, click More info → Run anyway to start FXLadder Studio.",
    faq_lin_q: "🐧 Linux Executable & USB-to-RS232 Permissions:",
    faq_lin_a: "Grant executable permission and /dev/ttyUSB0 or /dev/ttyACM0 serial access with:",

    dl_tag: "DOWNLOAD RELEASES",
    dl_title: "Download FXLadder Studio",
    dl_subtitle: "Free & Open-Source (MIT OR Apache-2.0) — Get the latest pre-built Windows and Linux packages directly from GitHub Releases.",
    an_views_lbl: "👁️ Total Website Visits (Page Views)",
    an_dl_lbl: "⬇️ Total Release Downloads",
    an_stars_lbl: "⭐ GitHub Stars & Forks",
    an_env_lbl: "💻 Detected OS & Browser",
    footer_views_lbl: "Visitors:",
    dl_win_sub: "For Windows 10 / 11 (64-bit)",
    dl_win_l1: "Standalone executable (fxladder-studio.exe)",
    dl_win_l2: "Supports FX3U / FX3U Clone & PKS Factory Simulator Bridge",
    dl_win_l3: "Includes 14 bundled FX3U / FX1N .il examples",
    dl_win_btn: "⬇ Download for Windows",

    dl_lin_sub: "For Ubuntu 22.04+ / Debian 12+ / Arch / Fedora (x86_64, GLIBC 2.35+)",
    dl_lin_l1: "Fast native binary (Rust + egui 0.37)",
    dl_lin_l2: "Automatic USB-to-RS232 (/dev/ttyUSB*, /dev/ttyACM*) detection",
    dl_lin_l3: "Includes 14 bundled FX3U / FX1N .il examples",
    dl_lin_btn: "⬇ Download for Linux",

    don_tag: "SUPPORT & DONATE",
    don_title: "Support FXLadder Studio Development",
    don_subtitle: "If FXLadder Studio helps your projects, teaching, or automation work, consider supporting pksofttech.org to help fund ongoing development and new hardware features.",
    qr_scan_label: "Scan via Thai Banking App (PromptPay QR)",
    qr_zoom_hint: "🔍 Click QR image to enlarge",
    btn_copy_id: "Copy",
    btn_copied: "✔ Copied!",
    don_pp_title: "🇹🇭 PromptPay / Thai Bank Transfer",
    don_pp_desc: "Scan the PromptPay QR code on the left with any mobile banking app in Thailand, or copy the PromptPay ID below.",
    don_gh_title: "💜 GitHub Sponsors & Star Repository",
    don_gh_desc: "Sponsor ongoing open-source work via GitHub Sponsors or give the repository a ⭐ Star on GitHub.",
    don_gh_btn: "💜 GitHub Sponsors",
    don_star_btn: "⭐ Star on GitHub",
    don_bmc_title: "☕ Buy Me a Coffee",
    don_bmc_desc: "Buy the developer a coffee to support ongoing development via Buy Me a Coffee.",
    don_bmc_btn: "☕ Buy Me a Coffee",

    rep_tag: "BUG REPORT & FEEDBACK",
    rep_title: "Report System Bugs & Send Feedback",
    rep_subtitle: "As FXLadder Studio is currently in Pre-Release refinement, please report any bugs, simulation issues, or feature suggestions directly to the developer.",
    rep_direct_tag: "DIRECT DEVELOPER CONTACT",
    rep_card_title: "Send Bug Report via Email",
    rep_card_desc: "Click below to launch your email client with a pre-filled report template, or copy the email address to attach .il files and screenshots.",
    btn_copy_email: "Copy Email",
    rep_btn_email: "✉️ Email Bug Report (pksofttech@gmail.com)",
    rep_btn_gh: "🐞 Open GitHub Issue",
    rep_tips_title: "📋 Helpful Details to Include in Your Report",
    rep_tip_1: "Operating System version (e.g. Windows 10/11 or Ubuntu/Arch Linux)",
    rep_tip_2: "Steps to reproduce the issue, or attach the .il ladder circuit file",
    rep_tip_3: "Screenshots or any error messages displayed in the IDE",
    rep_tip_4: "PLC board details (FX3U-14MT / 24MT / 40MT) or PKS Factory Simulator Modbus TCP settings",

    footer_copy: "Developed by pksofttech.org • Mitsubishi FX3U / FX3U Clone Ladder IDE, Simulator & PKS Factory Simulator Bridge",
    modal_close: "Close Window"
  }
};

let currentLang = localStorage.getItem("fxladder_lang") || localStorage.getItem("laduino_lang") || "th";

function resolveInitialTheme() {
  const attr = document.documentElement.getAttribute("data-theme");
  if (attr && Object.prototype.hasOwnProperty.call(THEME_CONFIG, attr)) {
    return attr;
  }
  try {
    const saved = localStorage.getItem("fxladder_theme");
    if (saved && Object.prototype.hasOwnProperty.call(THEME_CONFIG, saved)) {
      return saved;
    }
  } catch (_) {}
  return "industrial";
}

let currentTheme = resolveInitialTheme();

function updateThemeUI() {
  const cfg = THEME_CONFIG[currentTheme] || THEME_CONFIG.industrial;
  const swatchEl = document.getElementById("theme-trigger-swatch");
  const labelEl = document.getElementById("theme-trigger-label");
  const ideFooterEl = document.getElementById("ide-canvas-footer");

  if (swatchEl) {
    swatchEl.style.background = cfg.swatch;
  }
  if (labelEl) {
    labelEl.textContent = currentLang === "en" ? cfg.shortEn : cfg.shortTh;
  }
  if (ideFooterEl) {
    ideFooterEl.textContent = `FX3U / FX3U Clone Canvas • 4 Schematic Styles • Ctrl+C / Ctrl+V • ${cfg.footerLabel}`;
  }

  document.querySelectorAll(".theme-option[data-theme-choice]").forEach((opt) => {
    const isActive = opt.getAttribute("data-theme-choice") === currentTheme;
    opt.classList.toggle("active", isActive);
    opt.setAttribute("aria-checked", isActive ? "true" : "false");
  });
}

function setTheme(themeId) {
  const nextTheme = Object.prototype.hasOwnProperty.call(THEME_CONFIG, themeId)
    ? themeId
    : "industrial";
  currentTheme = nextTheme;
  document.documentElement.setAttribute("data-theme", currentTheme);
  try {
    localStorage.setItem("fxladder_theme", currentTheme);
  } catch (_) {}

  updateThemeUI();
  renderSimSvg();
  renderIdeShowcase();
}

function initThemePicker() {
  const picker = document.getElementById("theme-picker");
  const triggerBtn = document.getElementById("theme-picker-btn");
  const options = Array.from(document.querySelectorAll(".theme-option[data-theme-choice]"));

  if (!picker || !triggerBtn) {
    updateThemeUI();
    return;
  }

  const setOpen = (isOpen) => {
    picker.classList.toggle("open", isOpen);
    triggerBtn.setAttribute("aria-expanded", isOpen ? "true" : "false");
  };

  triggerBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    const willOpen = !picker.classList.contains("open");
    setOpen(willOpen);
    if (willOpen) {
      const activeOpt = options.find((o) => o.getAttribute("data-theme-choice") === currentTheme);
      activeOpt?.focus();
    }
  });

  options.forEach((opt, idx) => {
    opt.addEventListener("click", () => {
      const choice = opt.getAttribute("data-theme-choice") || "industrial";
      setTheme(choice);
      setOpen(false);
      triggerBtn.focus();
    });

    opt.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        options[(idx + 1) % options.length]?.focus();
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        options[(idx - 1 + options.length) % options.length]?.focus();
      } else if (e.key === "Home") {
        e.preventDefault();
        options[0]?.focus();
      } else if (e.key === "End") {
        e.preventDefault();
        options[options.length - 1]?.focus();
      }
    });
  });

  document.addEventListener("click", (e) => {
    if (!picker.contains(e.target)) {
      setOpen(false);
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && picker.classList.contains("open")) {
      setOpen(false);
      triggerBtn.focus();
    }
  });

  setTheme(currentTheme);
}

// Interactive Hero Ladder State (FX3U)
const simState = {
  x0: false, // START_PB (NO)
  x1: false, // STOP_PB (NC -> false = closed/conducting, true = pressed/open)
  y0: false  // MOTOR_RUN (Coil + Seal-in contact)
};

function evaluateSim() {
  const startBranch = simState.x0 || simState.y0;
  const stopClosed = !simState.x1;
  simState.y0 = startBranch && stopClosed;
  renderSimSvg();
}

function renderSimSvg() {
  const pal = (THEME_CONFIG[currentTheme] || THEME_CONFIG.industrial).svg;
  const hotColor = pal.hot;
  const offColor = pal.off;
  const accentColor = pal.accent;
  const dangerColor = pal.danger;

  const wStart = simState.x0 ? hotColor : accentColor;
  const wSeal = simState.y0 ? hotColor : accentColor;
  const branchOut = simState.x0 || simState.y0;
  const wMid = branchOut ? hotColor : offColor;
  const wStop = !simState.x1 ? (branchOut ? hotColor : accentColor) : dangerColor;
  const wCoil = simState.y0 ? hotColor : offColor;

  const setStroke = (id, col) => {
    const el = document.getElementById(id);
    if (el) {
      el.setAttribute("stroke", col);
      el.style.stroke = col;
    }
  };

  setStroke("wire-start", simState.x0 ? hotColor : offColor);
  setStroke("contact-start-1", wStart);
  setStroke("contact-start-2", wStart);

  setStroke("wire-seal", simState.y0 ? hotColor : offColor);
  setStroke("contact-seal-1", wSeal);
  setStroke("contact-seal-2", wSeal);

  setStroke("wire-mid", wMid);
  setStroke("wire-to-stop", wMid);
  setStroke("contact-stop-1", wStop);
  setStroke("contact-stop-2", wStop);
  setStroke("contact-stop-slash", wStop);

  setStroke("wire-out", wCoil);
  setStroke("coil-left", wCoil);
  setStroke("coil-right", wCoil);

  const simSvg = document.getElementById("sim-svg");
  if (simSvg) {
    simSvg.querySelectorAll(".svg-rail-l1").forEach((el) => el.setAttribute("stroke", pal.l1));
    simSvg.querySelectorAll(".svg-rail-l2").forEach((el) => el.setAttribute("stroke", pal.l2));
    simSvg.querySelectorAll(".svg-wire-hot").forEach((el) => el.setAttribute("stroke", pal.hot));
    simSvg.querySelectorAll(".svg-lbl-device").forEach((el) => el.setAttribute("fill", pal.accent));
    simSvg.querySelectorAll(".svg-lbl-coil").forEach((el) => el.setAttribute("fill", pal.coil));
    simSvg.querySelectorAll(".svg-lbl-sub").forEach((el) => el.setAttribute("fill", pal.subtext));
  }

  const btnStart = document.getElementById("btn-sim-start");
  const btnStop = document.getElementById("btn-sim-stop");
  const motorBadge = document.getElementById("sim-motor-badge");

  if (btnStart) {
    btnStart.classList.toggle("active-on", simState.x0);
    btnStart.textContent = `X0 START_PB: ${simState.x0 ? "ON (1)" : "OFF (0)"}`;
  }
  if (btnStop) {
    btnStop.classList.toggle("active-stop", simState.x1);
    btnStop.textContent = `X1 STOP_PB (NC): ${simState.x1 ? "PRESSED (1)" : "NORMAL (0)"}`;
  }
  if (motorBadge) {
    motorBadge.classList.toggle("energized", simState.y0);
    motorBadge.textContent = simState.y0
      ? "● Y0 MOTOR_RUN = ON (1)"
      : "○ Y0 MOTOR_RUN = OFF (0)";
  }

  const ilCode = document.getElementById("sim-il-preview");
  if (ilCode) {
    ilCode.textContent =
      `(* Network 01: Motor Start/Stop [Energized=${simState.y0 ? 1 : 0}] *)\n` +
      `    LD   X0        (* START_PB = ${simState.x0 ? 1 : 0} *)\n` +
      `    OR   Y0        (* MOTOR_RUN Seal-in = ${simState.y0 ? 1 : 0} *)\n` +
      `    ANI  X1        (* STOP_PB NC = ${!simState.x1 ? 1 : 0} *)\n` +
      `    OUT  Y0        (* Output Coil => ${simState.y0 ? 1 : 0} *)`;
  }
}

// Bundled FX3U Example Programs Preview (synced with example/*.il)
const EXAMPLES_DATA = [
  {
    titleTh: "01_motor_start_stop.il — วงจรควบคุมมอเตอร์ Start / Stop ค้างสถานะ",
    titleEn: "01_motor_start_stop.il — Motor Start / Stop with Self-Holding Seal-in",
    descTh: "พื้นฐานการเขียนวงจร Self-Holding (Latching) ด้วย X0/X1/X2 และเอาต์พุต Y0/Y1/Y2 สำหรับ Mitsubishi FX3U-40MT",
    descEn: "Standard industrial 3-wire motor control with parallel seal-in contact (Y0) and NC stop/overload interlocks.",
    code: `(* ==================================================================== *)
(* Mitsubishi PLC FX3U-40MT Instruction List (IL) Program               *)
(* Target Hardware: Mitsubishi PLC FX3U-40MT                            *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    (* --- Digital Inputs (X0..X27) --- *)
    START_PB AT X0 : BOOL; (* Start Pushbutton (NO) *)
    STOP_PB AT X1 : BOOL; (* Stop Pushbutton (NC) *)
    OVERLOAD AT X2 : BOOL; (* Thermal Overload Relay (NC) *)

    (* --- Digital Outputs (Y0..Y17) --- *)
    MOTOR_RUN AT Y0 : BOOL; (* Main Motor Contactor *)
    LAMP_RUN AT Y1 : BOOL; (* Green Run Indicator Lamp *)
    LAMP_FAULT AT Y2 : BOOL; (* Red Overload Fault Alarm Lamp *)
END_VAR

(* Network 01: Motor Start/Stop with Self-Holding (X0=Start, X1=Stop, X2=Overload) *)
    LD   X0
    OR   Y0
    ANI  X1
    ANI  X2
    OUT  Y0

(* Network 02: Green Run Indicator Lamp (Y1 ON when Motor Y0 is Running) *)
    LD   Y0
    OUT  Y1

(* Network 03: Red Overload Fault Alarm Lamp (Y2 ON when Overload X2 Trips) *)
    LD   X2
    OUT  Y2

END`
  },
  {
    titleTh: "02_star_delta_timer.il — วงจรกลับเฟสสตาร์ทมอเตอร์ Star-Delta อัตโนมัติ",
    titleEn: "02_star_delta_timer.il — Automatic Star-Delta Motor Starter with TON Timer",
    descTh: "ใช้ไทเมอร์ T0 (K30 = 3000ms) สลับคอนแทคเตอร์จาก Star (Y1) ไปเป็น Delta (Y2) พร้อม Interlock ป้องกันการชนกัน",
    descEn: "Uses 100ms timer T0 (K30 = 3.0s) to transition from Star (Y1) to Delta (Y2) with electrical interlock.",
    code: `(* ==================================================================== *)
(* Mitsubishi PLC FX3U-40MT Instruction List (IL) Program               *)
(* Target Hardware: Mitsubishi PLC FX3U-40MT                            *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    (* --- Digital Inputs (X0..X27) --- *)
    START_PB AT X0 : BOOL; (* Start Pushbutton (NO) *)
    STOP_PB AT X1 : BOOL; (* Stop Pushbutton (NC) *)

    (* --- Digital Outputs (Y0..Y17) --- *)
    KM_MAIN AT Y0 : BOOL; (* Main Contactor (KM1) *)
    KM_STAR AT Y1 : BOOL; (* Star Contactor (KM2) *)
    KM_DELTA AT Y2 : BOOL; (* Delta Contactor (KM3) *)

    (* --- Timers (T0..T255) --- *)
    T0 : TON; (* Preset: 3000ms | Star-to-Delta Changeover Timer *)
END_VAR

(* Network 01: Main Contactor (Y0) Start/Stop Latching *)
    LD   X0
    OR   Y0
    ANI  X1
    OUT  Y0

(* Network 02: Star-to-Delta Changeover Timer (T0 = K30 / 3000 ms) *)
    LD   Y0
    OUT  T0 K30

(* Network 03: Star Contactor (Y1) - Active before T0 finishes, interlocked with Y2 *)
    LD   Y0
    ANI  T0
    ANI  Y2
    OUT  Y1

(* Network 04: Delta Contactor (Y2) - Active after T0 finishes, interlocked with Y1 *)
    LD   Y0
    AND  T0
    ANI  Y1
    OUT  Y2

END`
  },
  {
    titleTh: "09_fx3u_modbus_rs485.il — สื่อสาร Modbus RTU Master บน FX3U ด้วย D8400/D8401/D8409 และ ADPRW",
    titleEn: "09_fx3u_modbus_rs485.il — FX3U RS-485 Modbus RTU Master (D8400/D8401/D8409 & ADPRW)",
    descTh: "ตัวอย่างตั้งค่า FX3U CH1 (D8400=H3081, D8401=H0000, D8409=H0032) และสั่งงาน ADPRW (FC06/FC03) ร่วมกับ M8002, M8013, M8029",
    descEn: "Demonstrates FX3U CH1 Modbus RTU Master setup (D8400/D8401/D8409) and ADPRW (FC06/FC03) instructions with M8002/M8013/M8029 flags.",
    code: `(* ==================================================================== *)
(* Mitsubishi PLC FX3U Instruction List (IL) Program                    *)
(* Target Hardware: Mitsubishi PLC FX3U                                 *)
(* Generated by uPLC Studio [PksofttecH]                                *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    (* --- Digital Inputs (X0..X1) --- *)
    MB_WRITE_PB AT X0 : BOOL; (* Pin: X0 | Symbol: MB_WRITE_PB | Trigger Modbus FC06 Write D20 -> Slave 1 Reg 0 *)
    MB_READ_PB AT X1 : BOOL; (* Pin: X1 | Symbol: MB_READ_PB | Manual Modbus FC03 Read Slave 1 Reg 0..1 -> D10..D11 *)

    (* --- Digital Outputs (Y0..Y1) --- *)
    MB_DONE_LAMP AT Y0 : BOOL; (* Pin: Y0 | Symbol: MB_DONE_LAMP | Modbus Instruction Complete M8029 *)
    MB_HEARTBEAT AT Y1 : BOOL; (* Pin: Y1 | Symbol: MB_HEARTBEAT | 1s PLC RUN Heartbeat LED M8013 *)
END_VAR

(* Network 01: FX3U Ch1: 9600 bps, 8N1, Modbus RTU *)
    LD   M8002
    MOV  H3081 D8400

(* Network 02: FX3U Ch1: Modbus RTU Master *)
    LD   M8002
    MOV  H0000 D8401

(* Network 03: FX3U Ch1: Response Timeout = 500ms *)
    LD   M8002
    MOV  H0032 D8409

(* Network 04: Preload default write value D20 = 1234 on first scan *)
    LD   M8002
    MOV  K1234 D20

(* Network 05: Modbus FC06 Write D20 to Slave 1 Addr 0 (trigger via X0 or Online Force M0) *)
    LD   X0
    OR   M0
    ADPRW K1 H06 K0 K1 D20

(* Network 06: Modbus FC03 Read 2 regs from Slave 1 Addr 0 into D10..D11 *)
    LD   X1
    OR   M8013
    ADPRW K1 H03 K0 K2 D10

(* Network 07: Modbus Instruction Complete Indicator (M8029 -> Y0) *)
    LD   M8029
    OUT  Y0

(* Network 08: 1s PLC RUN Heartbeat LED (M8013 -> Y1) *)
    LD   M8013
    OUT  Y1

END`
  },
  {
    titleTh: "17_pks_factory_sim_from_a_to_b.il — เชื่อมต่อ PKS Factory Simulator ฉาก From A to B ผ่าน Modbus TCP",
    titleEn: "17_pks_factory_sim_from_a_to_b.il — PKS Factory Simulator Starter Scene: From A to B (Modbus TCP)",
    descTh: "ควบคุมสายพานลำเลียงใน PKS Factory Simulator (https://pksofttech.github.io/pks_factory_simulator/) ผ่าน Modbus TCP Bridge (พอร์ต 1502)",
    descEn: "Drives the PKS Factory Simulator (https://pksofttech.github.io/pks_factory_simulator/) 'From A to B' conveyor scene over Modbus TCP (Port 1502).",
    code: `(* ==================================================================== *)
(* Mitsubishi PLC FX3U-40MT Instruction List (IL) Program               *)
(* PKS Factory Simulator: https://pksofttech.github.io/pks_factory_simulator/ *)
(* Starter Scene: From A to B (Modbus TCP Bridge, Port 1502)            *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    (* --- Digital Inputs (X0..X27) --- *)
    SENSOR_A AT X0 : BOOL; (* Pin: X0 | Start Point A Sensor (DI 0) *)
    SENSOR_B AT X1 : BOOL; (* Pin: X1 | End Point B Sensor (DI 1) *)

    (* --- Digital Outputs (Y0..Y17) --- *)
    CONVEYOR AT Y0 : BOOL; (* Pin: Y0 | Entry Conveyor Motor (COIL 0) *)
END_VAR

(* Network 01: Start Conveyor when Box triggers Sensor A (X0 -> SET Y0) *)
    LD   X0
    SET  Y0

(* Network 02: Stop Conveyor when Box reaches Sensor B (X1 -> RST Y0) *)
    LD   X1
    RST  Y0

END`
  }
];

let currentExampleIdx = 0;

function renderExample(idx) {
  currentExampleIdx = idx;
  const item = EXAMPLES_DATA[idx] || EXAMPLES_DATA[0];
  const titleEl = document.getElementById("example-title");
  const descEl = document.getElementById("example-desc");
  const codeEl = document.getElementById("example-code-content");

  if (titleEl) titleEl.textContent = currentLang === "th" ? item.titleTh : item.titleEn;
  if (descEl) descEl.textContent = currentLang === "th" ? item.descTh : item.descEn;
  if (codeEl) codeEl.textContent = item.code;

  document.querySelectorAll(".example-tab").forEach((btn, i) => {
    btn.classList.toggle("active", i === idx);
  });
}

function setLanguage(lang) {
  currentLang = lang === "en" ? "en" : "th";
  localStorage.setItem("fxladder_lang", currentLang);
  document.documentElement.lang = currentLang;

  const dict = I18N[currentLang];
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (dict[key]) {
      el.textContent = dict[key];
    }
  });

  document.getElementById("lang-th")?.classList.toggle("active", currentLang === "th");
  document.getElementById("lang-en")?.classList.toggle("active", currentLang === "en");

  const acctNameEl = document.getElementById("promptpay-acct-name");
  if (acctNameEl) {
    acctNameEl.textContent =
      currentLang === "th" ? SITE_CONFIG.promptPayNameTh : SITE_CONFIG.promptPayNameEn;
  }

  renderExample(currentExampleIdx);
  updateThemeUI();
  renderIdeShowcase();
}

function applySiteConfig() {
  const bindHref = (id, url) => {
    const el = document.getElementById(id);
    if (el) el.setAttribute("href", url);
  };

  bindHref("hero-dl-btn", SITE_CONFIG.releasesUrl);
  bindHref("dl-win-link", SITE_CONFIG.windowsDownloadUrl);
  bindHref("dl-lin-link", SITE_CONFIG.linuxDownloadUrl);
  bindHref("don-gh-link", SITE_CONFIG.githubSponsorsUrl);
  bindHref("don-star-link", SITE_CONFIG.githubRepoUrl);
  bindHref("don-bmc-link", SITE_CONFIG.buyMeACoffeeUrl);
  bindHref("footer-gh-link", SITE_CONFIG.githubRepoUrl);
  bindHref("footer-pks-sim-link", SITE_CONFIG.pksFactorySimUrl);

  const verBadge = document.getElementById("site-version-badge");
  if (verBadge) verBadge.textContent = SITE_CONFIG.version;

  const ppIdEl = document.getElementById("promptpay-id-text");
  if (ppIdEl) ppIdEl.textContent = SITE_CONFIG.promptPayId;

  const qrImg = document.getElementById("promptpay-qr-img");
  const qrModalImg = document.getElementById("promptpay-qr-modal-img");
  if (qrImg) qrImg.setAttribute("src", SITE_CONFIG.promptPayQrImage);
  if (qrModalImg) qrModalImg.setAttribute("src", SITE_CONFIG.promptPayQrImage);
}

document.addEventListener("DOMContentLoaded", () => {
  applySiteConfig();
  initThemePicker();
  setLanguage(currentLang);
  evaluateSim();

  document.getElementById("lang-th")?.addEventListener("click", () => setLanguage("th"));
  document.getElementById("lang-en")?.addEventListener("click", () => setLanguage("en"));

  document.getElementById("btn-sim-start")?.addEventListener("click", () => {
    simState.x0 = !simState.x0;
    evaluateSim();
  });

  document.getElementById("btn-sim-stop")?.addEventListener("click", () => {
    simState.x1 = !simState.x1;
    evaluateSim();
  });

  // Copy PromptPay ID
  const copyBtn = document.getElementById("copy-promptpay-btn");
  if (copyBtn) {
    copyBtn.addEventListener("click", () => {
      navigator.clipboard?.writeText(SITE_CONFIG.promptPayId);
      const dict = I18N[currentLang];
      copyBtn.textContent = dict.btn_copied;
      setTimeout(() => {
        copyBtn.textContent = I18N[currentLang].btn_copy_id;
      }, 1800);
    });
  }

  // Copy Report Email Address
  const copyEmailBtn = document.getElementById("copy-email-btn");
  if (copyEmailBtn) {
    copyEmailBtn.addEventListener("click", () => {
      navigator.clipboard?.writeText(SITE_CONFIG.reportEmail);
      copyEmailBtn.textContent = I18N[currentLang].btn_copied;
      setTimeout(() => {
        copyEmailBtn.textContent = I18N[currentLang].btn_copy_email;
      }, 1800);
    });
  }

  // QR Modal Zoom
  const qrModal = document.getElementById("qr-modal");
  document.getElementById("promptpay-qr-img")?.addEventListener("click", () => {
    qrModal?.classList.add("open");
  });
  document.getElementById("close-qr-modal")?.addEventListener("click", () => {
    qrModal?.classList.remove("open");
  });
  qrModal?.addEventListener("click", (e) => {
    if (e.target === qrModal) qrModal.classList.remove("open");
  });

  // Example Tabs & Copy IL Code
  renderExample(0);
  document.querySelectorAll(".example-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = parseInt(btn.getAttribute("data-example") || "0", 10);
      renderExample(idx);
    });
  });

  const copyExBtn = document.getElementById("copy-example-btn");
  if (copyExBtn) {
    copyExBtn.addEventListener("click", () => {
      const item = EXAMPLES_DATA[currentExampleIdx] || EXAMPLES_DATA[0];
      navigator.clipboard?.writeText(item.code);
      copyExBtn.textContent = I18N[currentLang].btn_copied;
      setTimeout(() => {
        copyExBtn.textContent = I18N[currentLang].btn_copy_il;
      }, 1800);
    });
  }

  // Mobile Menu Drawer Toggle
  const mobileMenuBtn = document.getElementById("mobile-menu-btn");
  const navMenu = document.getElementById("nav-links-menu");
  if (mobileMenuBtn && navMenu) {
    const icon = mobileMenuBtn.querySelector(".mobile-menu-icon");
    const closeMobileMenu = () => {
      navMenu.classList.remove("mobile-open");
      mobileMenuBtn.setAttribute("aria-expanded", "false");
      if (icon) icon.textContent = "+";
    };

    mobileMenuBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      const isOpen = navMenu.classList.toggle("mobile-open");
      mobileMenuBtn.setAttribute("aria-expanded", isOpen ? "true" : "false");
      if (icon) icon.textContent = isOpen ? "×" : "+";
    });

    navMenu.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", () => closeMobileMenu());
    });

    document.addEventListener("click", (e) => {
      if (!navMenu.contains(e.target) && !mobileMenuBtn.contains(e.target)) {
        closeMobileMenu();
      }
    });

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeMobileMenu();
      }
    });
  }

  // Initialize Interactive IDE v0.4.0 Showcase
  initIdeShowcase();

  // Initialize Hardware Pill Tabs
  initHardwareTabs();

  // Copy SHA-256 Checksum Handlers
  document.querySelectorAll(".checksum-copy-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const targetId = btn.getAttribute("data-copy-target");
      const codeEl = targetId ? document.getElementById(targetId) : null;
      if (!codeEl) return;
      navigator.clipboard?.writeText((codeEl.textContent || "").trim());
      btn.textContent = I18N[currentLang].btn_copied;
      setTimeout(() => {
        btn.textContent = I18N[currentLang].btn_copy_id;
      }, 1800);
    });
  });

  // Back-to-Top Floating Button
  const backToTopBtn = document.getElementById("back-to-top-btn");
  if (backToTopBtn) {
    const toggleBackToTop = () => {
      backToTopBtn.classList.toggle("visible", window.scrollY > 500);
    };
    window.addEventListener("scroll", toggleBackToTop, { passive: true });
    toggleBackToTop();
    backToTopBtn.addEventListener("click", () => {
      window.scrollTo({ top: 0, behavior: "smooth" });
    });
  }

  // Initialize FX3U Clone Board Profiles Reference
  initIoConfigShowcase();

  // Initialize Visitor & Download Analytics
  initVisitorAnalytics();
});

let ideShowcaseMode = "valid";

function renderIdeShowcase() {
  const el1 = document.getElementById("ide-el-1");
  const el2 = document.getElementById("ide-el-2");
  const wireMid = document.getElementById("ide-wire-mid");
  const errRing = document.getElementById("ide-err-ring");
  const lbl1 = document.getElementById("ide-el-1-lbl");
  const lbl2 = document.getElementById("ide-el-2-lbl");
  const listEl = document.getElementById("ide-validator-list");
  const btnValid = document.getElementById("btn-ide-valid");
  const btnErr = document.getElementById("btn-ide-err");

  if (!listEl) return;

  const pal = (THEME_CONFIG[currentTheme] || THEME_CONFIG.industrial).svg;
  const isErr = ideShowcaseMode === "error";

  btnValid?.classList.toggle("active", !isErr);
  btnErr?.classList.toggle("active", isErr);

  if (errRing) {
    errRing.style.display = isErr ? "block" : "none";
    errRing.setAttribute("stroke", pal.danger);
  }

  if (el1) {
    el1.innerHTML = isErr
      ? `<path d="M 94 42 C 82 50, 82 70, 94 78" fill="none" stroke="${pal.danger}" stroke-width="3.5" stroke-linecap="round" />` +
        `<path d="M 114 42 C 126 50, 126 70, 114 78" fill="none" stroke="${pal.danger}" stroke-width="3.5" stroke-linecap="round" />`
      : `<line x1="90" y1="42" x2="90" y2="78" stroke="${pal.accent}" stroke-width="3.5" stroke-linecap="round" />` +
        `<line x1="118" y1="42" x2="118" y2="78" stroke="${pal.accent}" stroke-width="3.5" stroke-linecap="round" />`;
  }

  if (el2) {
    const col2 = isErr ? pal.warn : pal.accent;
    el2.querySelectorAll("line").forEach((ln) => {
      ln.setAttribute("stroke", col2);
      ln.style.stroke = col2;
    });
  }

  if (wireMid) {
    const midCol = isErr ? pal.danger : pal.hot;
    wireMid.setAttribute("stroke", midCol);
    wireMid.style.stroke = midCol;
  }

  if (lbl1) {
    const lbl1Col = isErr ? pal.danger : pal.accent;
    lbl1.textContent = isErr ? "Y0" : "X0";
    lbl1.setAttribute("fill", lbl1Col);
    lbl1.style.fill = lbl1Col;
  }

  if (lbl2) {
    const lbl2Col = isErr ? pal.warn : pal.accent;
    lbl2.textContent = "X1";
    lbl2.setAttribute("fill", lbl2Col);
    lbl2.style.fill = lbl2Col;
  }

  const ideSvg = document.getElementById("ide-showcase-svg");
  if (ideSvg) {
    ideSvg.querySelectorAll(".svg-rail-l1").forEach((el) => el.setAttribute("stroke", pal.l1));
    ideSvg.querySelectorAll(".svg-rail-l2").forEach((el) => el.setAttribute("stroke", pal.l2));
    ideSvg.querySelectorAll(".svg-wire-idle").forEach((el) => el.setAttribute("stroke", pal.off));
    ideSvg.querySelectorAll(".svg-coil-path").forEach((el) => el.setAttribute("stroke", pal.coil));
    ideSvg.querySelectorAll(".svg-lbl-coil").forEach((el) => el.setAttribute("fill", pal.coil));
    ideSvg.querySelectorAll(".svg-lbl-sub").forEach((el) => el.setAttribute("fill", pal.subtext));
  }

  const isTh = currentLang === "th";
  if (!isErr) {
    listEl.innerHTML = `
      <div class="ide-diag-item ok">
        ${
          isTh
            ? "✔ [OK] โครงสร้าง Topology ถูกต้องตามมาตรฐาน FX3U / FX3U Clone — 0 Errors"
            : "✔ [OK] Topology valid for FX3U / FX3U Clone — 0 Errors"
        }
      </div>
      <div class="ide-diag-item info">
        ${
          isTh
            ? "ℹ [INFO] พร้อมคอมไพล์เป็น FX Machine Code (0x805C) หรือรันบน PKS Factory Simulator"
            : "ℹ [INFO] Ready to compile to FX Machine Code (0x805C) or run in PKS Factory Simulator"
        }
      </div>
    `;
  } else {
    listEl.innerHTML = `
      <div class="ide-diag-item err">
        ${
          isTh
            ? "✖ [ERR-01] STRICT_EDITOR: ห้ามวาง Output Coil (Y0) หน้าหน้าสัมผัส Contact (X1)"
            : "✖ [ERR-01] STRICT_EDITOR: Output Coil (Y0) cannot precede Contact (X1)"
        }
      </div>
      <div class="ide-diag-item info">
        ${
          isTh
            ? "ℹ [GUARD] ระงับการคอมไพล์อัตโนมัติ — ย้าย Coil ไปไว้ชิดรางขวา (L2) เพื่อแก้ไข"
            : "ℹ [GUARD] Compilation blocked — move Output Coil to the right-hand rail (L2) to fix"
        }
      </div>
    `;
  }
}

function initIdeShowcase() {
  const btnValid = document.getElementById("btn-ide-valid");
  const btnErr = document.getElementById("btn-ide-err");
  if (!btnValid || !btnErr) return;

  btnValid.addEventListener("click", () => {
    ideShowcaseMode = "valid";
    renderIdeShowcase();
  });

  btnErr.addEventListener("click", () => {
    ideShowcaseMode = "error";
    renderIdeShowcase();
  });

  renderIdeShowcase();
}

function initHardwareTabs() {
  const tabs = document.querySelectorAll(".hw-tab");
  const panels = document.querySelectorAll(".hw-tab-panel");
  if (!tabs.length || !panels.length) return;

  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.getAttribute("data-hw-tab");
      tabs.forEach((t) => t.classList.toggle("active", t === tab));
      panels.forEach((p) => {
        p.classList.toggle("active", p.getAttribute("data-hw-panel") === target);
      });
    });
  });
}

function formatBytes(bytes) {
  const num = Number(bytes || 0);
  if (!num || num <= 0) return "";
  if (num >= 1024 * 1024) return `${(num / (1024 * 1024)).toFixed(1)} MB`;
  if (num >= 1024) return `${Math.round(num / 1024)} KB`;
  return `${num} B`;
}

/**
 * Interactive FX3U Clone Board Profiles & Serial Parameters in #hardware section
 */
function initIoConfigShowcase() {
  const tbody = document.getElementById("iocfg-pin-rows");
  if (!tbody) return;

  const FX3U_MODELS = [
    {
      model: "FX3U-14MT / 14MR",
      inputs: "8 DI (X0..X7)",
      outputs: "6 DO (Y0..Y5)",
      serial: "RS-232 9600–115200 7E1 • RS-485 (D8120/D8400)",
      memory: "0x805C (Max 4,000 bytes)"
    },
    {
      model: "FX3U-24MT / 24MR",
      inputs: "14 DI (X0..X15)",
      outputs: "10 DO (Y0..Y11)",
      serial: "RS-232 9600–115200 7E1 • RS-485 (D8120/D8400)",
      memory: "0x805C (Max 4,000 bytes)"
    },
    {
      model: "FX3U-40MT / 40MR",
      inputs: "24 DI (X0..X27)",
      outputs: "16 DO (Y0..Y17)",
      serial: "RS-232 9600–115200 7E1 • RS-485 (D8120/D8400)",
      memory: "0x805C (Max 4,000 bytes)"
    }
  ];

  const toastEl = document.getElementById("iocfg-status-toast");

  const setToast = (msgTh, msgEn, isSuccess = true) => {
    if (!toastEl) return;
    toastEl.textContent = currentLang === "en" ? msgEn : msgTh;
    toastEl.style.color = isSuccess ? "var(--text-pill-emerald)" : "var(--accent-cyan)";
  };

  tbody.innerHTML = "";
  FX3U_MODELS.forEach((row) => {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td class="mono-cell">${row.model}</td>
      <td class="mono-cell">${row.inputs}</td>
      <td class="mono-cell">${row.outputs}</td>
      <td class="col-sep">│</td>
      <td class="mono-cell">${row.serial}</td>
      <td class="mono-cell">${row.memory}</td>
    `;
    tbody.appendChild(tr);
  });

  document.getElementById("btn-iocfg-read")?.addEventListener("click", () => {
    setToast(
      "📥 [FX Serial 38400 7E1] อ่าน PLC Parameter Header (0x8000..0x805B) และ Program (0x805C) พร้อมแก้ไขใน IDE!",
      "📥 [FX Serial 38400 7E1] Read PLC Parameter Header (0x8000..0x805B) & Program (0x805C)!",
      false
    );
  });

  document.getElementById("btn-iocfg-apply")?.addEventListener("click", () => {
    const now = new Date().toLocaleTimeString();
    setToast(
      `🕒 ซิงก์นาฬิกา PLC Real-Time Clock (D8013..D8019) ตามเวลาคอมพิวเตอร์ (${now}) เรียบร้อย!`,
      `🕒 Synced PLC Real-Time Clock (D8013..D8019) to host PC time (${now})!`
    );
  });

  document.getElementById("btn-iocfg-reset")?.addEventListener("click", () => {
    setToast(
      "✔ พร้อมเชื่อมต่อบอร์ด Mitsubishi FX3U / FX3U Clone (RS-232 38400 7E1)",
      "✔ Ready to connect Mitsubishi FX3U / FX3U Clone (RS-232 38400 7E1)"
    );
  });
}

/**
 * ระบบนับสถิติผู้เยี่ยมชมเว็บไซต์และยอดดาวน์โหลด (Visitor & Download Analytics)
 */
function initVisitorAnalytics() {
  // 1. Optional Google Analytics 4 (gtag.js)
  if (SITE_CONFIG.googleAnalyticsId && SITE_CONFIG.googleAnalyticsId.startsWith("G-")) {
    const gaScript = document.createElement("script");
    gaScript.async = true;
    gaScript.src = `https://www.googletagmanager.com/gtag/js?id=${SITE_CONFIG.googleAnalyticsId}`;
    document.head.appendChild(gaScript);
    window.dataLayer = window.dataLayer || [];
    function gtag() {
      window.dataLayer.push(arguments);
    }
    gtag("js", new Date());
    gtag("config", SITE_CONFIG.googleAnalyticsId);
  }

  // 2. Detect Client Environment (OS / Browser)
  const envEl = document.getElementById("stat-client-env");
  if (envEl) {
    const ua = navigator.userAgent || "";
    let os = "Desktop";
    if (/Windows/i.test(ua)) os = "Windows";
    else if (/Linux/i.test(ua) && !/Android/i.test(ua)) os = "Linux";
    else if (/Mac OS X/i.test(ua) && !/iPhone|iPad/i.test(ua)) os = "macOS";
    else if (/Android/i.test(ua)) os = "Android";
    else if (/iPhone|iPad/i.test(ua)) os = "iOS";

    let browser = "Browser";
    if (/Edg\//i.test(ua)) browser = "Edge";
    else if (/Chrome\//i.test(ua)) browser = "Chrome";
    else if (/Firefox\//i.test(ua)) browser = "Firefox";
    else if (/Safari\//i.test(ua)) browser = "Safari";

    envEl.textContent = `${os} • ${browser}`;
  }

  const ns = SITE_CONFIG.counterNamespace || "pksofttech-fxladder-studio";
  const abacusBase = `https://abacus.jasoncameron.dev`;

  // 3. Page Views Counter (hit once per browser session, otherwise get)
  const viewsEl = document.getElementById("stat-page-views");
  const footerViewsEl = document.getElementById("footer-visit-count");
  const sessionKey = "fxladder_visited_session";
  const alreadyVisited = sessionStorage.getItem(sessionKey);
  const viewEndpoint = alreadyVisited
    ? `${abacusBase}/get/${ns}/visits`
    : `${abacusBase}/hit/${ns}/visits`;

  fetch(viewEndpoint)
    .then((res) => (res.ok ? res.json() : Promise.reject(res.status)))
    .then((data) => {
      if (!alreadyVisited) sessionStorage.setItem(sessionKey, "1");
      const count = Number(data?.value || 1).toLocaleString();
      if (viewsEl) viewsEl.textContent = count;
      if (footerViewsEl) footerViewsEl.textContent = count;
    })
    .catch(() => {
      if (viewsEl) viewsEl.textContent = "1+";
      if (footerViewsEl) footerViewsEl.textContent = "1+";
    });

  // 4. GitHub Repository Stars & Releases Download Statistics
  const starsEl = document.getElementById("stat-gh-stars");
  const totalDlEl = document.getElementById("stat-total-downloads");
  const winDlEl = document.getElementById("stat-dl-win");
  const linDlEl = document.getElementById("stat-dl-lin");

  if (SITE_CONFIG.githubApiRepo) {
    // Fetch Repo Stars & Forks
    fetch(`https://api.github.com/repos/${SITE_CONFIG.githubApiRepo}`)
      .then((r) => (r.ok ? r.json() : null))
      .then((repo) => {
        if (repo && starsEl) {
          const stars = Number(repo.stargazers_count || 0);
          const forks = Number(repo.forks_count || 0);
          starsEl.textContent = `${stars.toLocaleString()} ★ / ${forks} ⑂`;
        }
      })
      .catch(() => {
        if (starsEl) starsEl.textContent = "GitHub";
      });

    // Fetch Per-Platform Download Counts from GitHub Releases
    fetch(`https://api.github.com/repos/${SITE_CONFIG.githubApiRepo}/releases`)
      .then((r) => (r.ok ? r.json() : []))
      .then((releases) => {
        let winCount = 0;
        let linCount = 0;
        let totalCount = 0;

        if (Array.isArray(releases) && releases.length > 0) {
          const latest = releases[0];
          if (latest.tag_name) {
            const verBadge = document.getElementById("site-version-badge");
            if (verBadge) verBadge.textContent = latest.tag_name;
          }
          (latest.assets || []).forEach((asset) => {
            const name = (asset.name || "").toLowerCase();
            const url = asset.browser_download_url;
            if (!url) return;

            const sizeStr = formatBytes(asset.size);
            const dateStr = asset.updated_at ? String(asset.updated_at).slice(0, 10) : "";
            const metaText = [sizeStr, dateStr].filter(Boolean).join(" • ");
            const digest =
              typeof asset.digest === "string" && asset.digest.trim()
                ? asset.digest.trim().replace(/^sha256:/i, "")
                : "";

            if (name.includes("windows-msvc") && name.endsWith(".zip")) {
              const winLink = document.getElementById("dl-win-link");
              if (winLink) winLink.setAttribute("href", url);
              const metaWin = document.getElementById("meta-dl-win");
              if (metaWin && metaText) metaWin.textContent = metaText;
              const shaWin = document.getElementById("sha-win-code");
              if (shaWin && digest) shaWin.textContent = digest;
            } else if (name.includes("linux") && name.endsWith(".tar.gz")) {
              const linLink = document.getElementById("dl-lin-link");
              if (linLink) linLink.setAttribute("href", url);
              const metaLin = document.getElementById("meta-dl-lin");
              if (metaLin && metaText) metaLin.textContent = metaText;
              const shaLin = document.getElementById("sha-lin-code");
              if (shaLin && digest) shaLin.textContent = digest;
            }
          });

          releases.forEach((rel) => {
            (rel.assets || []).forEach((asset) => {
              const name = (asset.name || "").toLowerCase();
              const dl = Number(asset.download_count || 0);
              totalCount += dl;
              if (name.includes("windows") || name.endsWith(".zip")) {
                winCount += dl;
              } else if (name.includes("linux") || name.endsWith(".tar.gz")) {
                linCount += dl;
              }
            });
          });
        }

        if (totalDlEl) totalDlEl.textContent = totalCount.toLocaleString();
        if (winDlEl) winDlEl.textContent = `${winCount.toLocaleString()} downloads`;
        if (linDlEl) linDlEl.textContent = `${linCount.toLocaleString()} downloads`;
      })
      .catch(() => {
        if (totalDlEl) totalDlEl.textContent = "0";
      });
  }

  // 5. Track Download Button Clicks in Abacus for Real-Time Click Analytics
  const trackDownloadClick = (buttonId, keyName, badgeEl) => {
    const btn = document.getElementById(buttonId);
    if (!btn) return;
    btn.addEventListener("click", () => {
      fetch(`${abacusBase}/hit/${ns}/${keyName}`).catch(() => {});
      if (badgeEl) {
        const currentMatch = (badgeEl.textContent || "0").match(/\d+/);
        const nextVal = currentMatch ? parseInt(currentMatch[0], 10) + 1 : 1;
        badgeEl.textContent = `${nextVal.toLocaleString()} downloads`;
      }
      if (totalDlEl) {
        const totalMatch = (totalDlEl.textContent || "0").replace(/,/g, "").match(/\d+/);
        if (totalMatch) {
          totalDlEl.textContent = (parseInt(totalMatch[0], 10) + 1).toLocaleString();
        }
      }
    });
  };

  trackDownloadClick("dl-win-link", "dl-windows", winDlEl);
  trackDownloadClick("dl-lin-link", "dl-linux", linDlEl);
}
