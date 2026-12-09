# School Printer Technical Specs & Printing Architecture

Reference document for building an application that wraps the school's **KONICA MINOLTA bizhub C458** network printer.

---

## 1. Network & Discovery

| Property | Value |
|---|---|
| **IP Address** | `192.168.48.255` *(valid host IP on the school's `/20` subnet)* |
| **Local Subnet** | `192.168.48.0/20` (`192.168.48.1` – `192.168.63.254`, netmask `255.255.240.0`, broadcast `192.168.63.255`) |
| **Default Gateway** | `192.168.50.1` |
| **Hostname** | `KM3D51EF` |
| **DNS-SD / Bonjour Name** | `KONICAMINOLTA-bizhub-C458-3D-51-EF` *(Note: mDNS/Bonjour discovery was not visible across Wi-Fi; connect by IP directly)* |
| **Web Admin (Web Connection)** | `http://192.168.48.255/` (redirects to `/wcd/index.html`) |
| **Supply Info XML** | `http://192.168.48.255:631/wcd/system_support.xml` |
| **AirPrint Info XML** | `http://192.168.48.255:631/wcd/a_network_airprint.xml` |
| **Printer Icons** | `http://192.168.48.255:631/wcd/DeviceIcon_{48,128,512}.png` |

### Open Ports & Protocols

| Port | Protocol | URI / Usage |
|---|---|---|
| `515/TCP` | **LPD (Line Printer Daemon)** | `lpd://192.168.48.255/` — currently configured in macOS CUPS with the Konica Minolta PS driver |
| `631/TCP` | **IPP (1.0, 1.1, 2.0)** | `ipp://192.168.48.255/ipp` (also `http://192.168.48.255/ipp`, `ipp://KM3D51EF/ipp`) — no TLS (`uri-security-supported: none`) |
| `9100/TCP` | **AppSocket / JetDirect (RAW)** | `socket://192.168.48.255:9100` — raw TCP stream for PJL + PostScript/PCL/PDF |
| `80/TCP` | **HTTP** | Konica Minolta Web Connection interface |
| `161/UDP` | **SNMP v1** | Community string `public` (readable for status/device queries) |

> **Routing Note:** If a Mac is running a split/full-tunnel VPN or TUN proxy (e.g., `198.18.0.1` on `utun`), ensure `192.168.48.0/20` stays routed directly over the local Wi-Fi interface (`en0`).

---

## 2. Hardware & Firmware Specs

Queried directly from the device via IPP (`Get-Printer-Attributes`) and SNMP:

- **Make & Model:** `KONICA MINOLTA bizhub C458`
- **Driver Family / Device ID:**
  ```text
  MFG:KONICA MINOLTA;CMD:PS,POSTSCRIPT,PCL;MDL:C658Series;CLS:PRINTER;DES:KONICA MINOLTA C658Series;CID:KM_PS_KonicaMinoltaClass1;
  ```
- **Firmware:** `MFP Controller` — `A79J0Y0-0100-GC2-X4(00)` (`GC2-X4`)
- **Print Speed:** `45 ppm` (monochrome and color)
- **Color Support:** Full color (`CMYK` native; IPP color modes: `auto`, `color`, `monochrome`, `process-monochrome`, `auto-monochrome`)
- **Resolution:** `600 dpi`
- **Margins:** `5 mm` (`500` hundredths of mm) on all four sides (`top`, `bottom`, `left`, `right`)
- **Duplex:** `one-sided`, `two-sided-long-edge`, `two-sided-short-edge` (and `Booklet` via KM PS driver)
- **Copies:** `1` – `9999` (collated or uncollated)
- **N-up (IPP):** `1`, `2`, `4`, `6`, `9`, `16`
- **Finishing Installed (reported via IPP):** `none`, `jog-offset` *(no active staple or hole-punch unit reported by IPP: `punching-hole-diameter-configured = 0`)*
- **Output Bin:** `Tray 1` (`top`, face-down, first-to-last stacking, 250-sheet capacity)

### Input Trays & Loaded Media (Observed Snapshot)

| Tray | IPP `media-source` | Capacity | Loaded Size | Loaded Media Type |
|---|---|---:|---|---|
| **Bypass Tray** | `by-pass-tray` | 150 sheets | Variable | Manual feed |
| **Tray 1** | `tray-1` | 500 sheets | A4 (`210×297 mm`) | `com.konicaminolta.stationery-heavyweight2` |
| **Tray 2** | `tray-2` | 500 sheets | A3 (`297×420 mm`) | `com.konicaminolta.stationery-heavyweight2` |
| **Tray 3** | `tray-3` | 500 sheets | A4 (`210×297 mm`) | `com.konicaminolta.stationery-heavyweight2` |
| **Tray 4** | `tray-4` | 500 sheets | A3 (`297×420 mm`) | `com.konicaminolta.stationery-heavyweight2` |

- **Default Media:** `iso_a4_210x297mm` (A4)
- **Supported Sizes:** A3, A4, A5, A6, B4/B5/B6 (JIS & ISO), SRA3, Letter, Legal, Ledger/Tabloid, Executive, Statement, Arch B, Kai 8/16, Envelopes (DL, C4/C5/C6, #10, Monarch, Chou 3/4, Kaku 1/2/3, You 3/4), and custom sizes from `88.9×139.7 mm` (`3.5×5.5 in`) up to `317.5×457.2 mm` (`12.5×18 in`).

---

## 3. Supported Document Formats & Limits

| MIME Type | Notes |
|---|---|
| `application/pdf` | **Preferred format** (`document-format-preferred`); PDF 1.7 (`iso-32000-1_2008`), max `65,536 KB` (64 MB) |
| `application/postscript` | PostScript Level 3 (used by the official Konica Minolta macOS driver) |
| `application/vnd.hp-PCL` | PCL |
| `image/jpeg` | Max `16,384 KB` (16 MB), max `15000×15000 px`, supports `cmyk`, `deep`, `icc`, `progressive` |
| `image/urf` | Apple Raster / AirPrint (`URF V1.4`, `RS600`, `W8`, `SRGB24`, `ADOBERGB24-48`, `DEVCMYK32`) |
| `text/plain`, `text/html`, `application/octet-stream` | Supported (`application/octet-stream` is IPP default) |

---

## 4. Live Status & Telemetry (for App Dashboard / Preflight)

Your app can poll live printer state, alerts, tray levels, and toner/consumable levels **without authentication** via IPP (`Get-Printer-Attributes` on `ipp://192.168.48.255/ipp`) or SNMP (`v1`, community `public`).

### Key IPP Telemetry Attributes
- `printer-state`: `idle`, `processing`, or `stopped`
- `printer-state-reasons`: e.g. `media-low-warning`, `marker-supply-empty-error`, `other-report`
- `printer-alert-description`: human-readable array (e.g., `Toner Filter Full`, `Toner Empty Yellow`, `Low Paper Tray1`, `Sleep`)
- `printer-is-accepting-jobs`: boolean
- `queued-job-count`: integer
- `printer-input-tray`: structured list with `maxcapacity`, `level`, `status`, `name`
- `marker-names`, `marker-types`, `marker-colors`, `marker-levels`, `marker-low-levels`, `marker-high-levels`:
  - Tracks 17 consumables: Toner Cartridges (C/M/Y/K), Drum Cartridges (C/M/Y/K), Developer Cartridges (C/M/Y/K), Waste Toner Box, Fusing Unit, Image Transfer Belt Unit, Transfer Roller Unit, and Toner Filter.
- `Identify-Printer` IPP operation is supported (`identify-actions-supported`: `flash`, `sound`).

### Example Telemetry Commands
```bash
# IPP attributes
ipptool -tv ipp://192.168.48.255/ipp get-printer-attributes.test

# SNMP basic identity
snmpget -v1 -c public 192.168.48.255 1.3.6.1.2.1.1.1.0 1.3.6.1.2.1.25.3.2.1.3.1
```

---

## 5. How Printing & ID/Password Authentication Work

### Why Generic AirPrint / IPP Fails with School Login
- IPP on this printer advertises `uri-authentication-supported = requesting-user-name` and `job-password-supported = 255` (`none`, `md5`, `sha`, `sha2-256`, `sha2-512`), **not** HTTP Basic/Digest auth.
- When printing via macOS's generic IPP Everywhere/AirPrint driver, macOS only sends the local macOS short username (e.g., `scottjenkins`) as `requesting-user-name` with no Konica Minolta auth headers.
- Konica Minolta's **User Authentication**, **Account Track**, and **ID & Print** expect proprietary **PJL (`@PJL SET ...`) headers** prepended to the print stream.

### Installed macOS Konica Minolta Driver Architecture
- **Package:** Konica Minolta C759/C658/C368/C287/C3851 Series macOS Driver **v11.9.0A** (`C759_C658_C368_C287_C3851_11.pkg`, supports Apple Silicon / macOS 15 Sequoia)
  - Direct download: `https://dl.konicaminolta.eu/en?tx_kmdownloadproxy_downloadproxy[fileId]=eb6d403e0fae336969cf627b3e38a647&tx_kmdownloadproxy_downloadproxy[documentId]=139511&tx_kmdownloadproxy_downloadproxy[system]=KonicaMinolta&tx_kmdownloadproxy_downloadproxy[language]=EN&type=1558521685`
  - SHA-256: `1e21d40a62e37222b350299f95496898e7934fef71421a4990f7e78f0bf91fe2`
- **PPD Path:** `/Library/Printers/PPDs/Contents/Resources/KONICAMINOLTAC458.gz`
- **CUPS Filter:** `/Library/Printers/KONICAMINOLTA/C759/Filters/psToKMC759PS` (converts `application/vnd.cups-postscript` into PJL-wrapped PostScript)
- **Filter PJL Spec File:** `/Library/Printers/KONICAMINOLTA/C759/Plist/FilterCustomize.plist`
- **PDE Plugins:** `/Library/Printers/KONICAMINOLTA/C759/PDEs/` (including `KONICA MINOLTA C759 Output.plugin`, which renders the macOS Print dialog's **Output Method** / Auth UI)
- **Configured CUPS Queue on This Mac:**
  - Queue Name: `KONICA_MINOLTA_bizhub_C458` (set as system & user default)
  - Device URI: `lpd://192.168.48.255/`
  - Model: `KONICA MINOLTA C458 PS`

### PJL Job Framing & Authentication Headers (from `FilterCustomize.plist`)

Every job produced by the official Konica Minolta driver is wrapped in a standard PJL envelope:

```text
<ESC>%-12345X@PJL JOB
@PJL SET KMDRIVER = ON
@PJL SET STRINGCODESET = UTF8
@PJL SET KMCOETYPE = 2
@PJL SET JOBNAME = "<job_name>"
@PJL SET USERNAME = "<mac_login_name>"
... (OutputMethod / Authentication PJL directives below) ...
@PJL ENTER LANGUAGE = POSTSCRIPT
<PostScript document body>
<ESC>%-12345X@PJL EOJ
<ESC>%-12345X
```
*(where `<ESC>` is byte `0x1B`, i.e., `\x1b%-12345X`)*

#### Output Method PJL Directives (`OutputMethod`)

| Mode | PPD Value | Emitted PJL |
|---|---|---|
| Normal Print | `Off` | `@PJL SET HOLD = OFF` |
| ID & Print (hold until login at screen) | `AuthPrint` | `@PJL SET HOLD = KMCERTSTORE` |
| Secure Print (PIN/ID release) | `Secure` | `@PJL SET HOLD = ON`<br>`@PJL SET HOLDTYPE = PRIVATE`<br>`@PJL SET KMJOBID = "<id>"`<br>`@PJL SET HOLDKEY2 = "<encrypted_password>"` |
| Proof Print | `ProofMode` | `@PJL SET HOLD = KMPROOF`<br>`@PJL SET HOLDTYPE = PUBLIC` |
| Save in User Box | `Store` | `@PJL SET BOXHOLD = STORE`<br>`@PJL SET BOXNUM = <num>`<br>`@PJL SET BOXFILENAME = "<name>"` |
| Save in User Box & Print | `StorePrint` | `@PJL SET BOXHOLD = STOREANDPRINT`<br>`@PJL SET BOXNUM = <num>`<br>`@PJL SET BOXFILENAME = "<name>"` |

#### User Authentication & Account Track PJL Directives

| Feature | CUPS Option | Emitted PJL |
|---|---|---|
| **User Authentication (Private User)** | `KMAuthentication=true`, `UserType=Private`, `UserName`, `UserKey` | `@PJL SET BOXHOLDTYPE = PRIVATE`<br>`@PJL SET KMUSERNAME = "<user_id>"`<br>`@PJL SET KMUSERKEY2 = "<encrypted_password>"` |
| **User Authentication (Public User)** | `KMAuthentication=true`, `UserType=Public`, `UserPublicKey` | `@PJL SET BOXHOLDTYPE = PUBLIC`<br>`@PJL SET KMUSERNAME = "Public"`<br>`@PJL SET KMUSERKEY2 = "<encrypted_password>"` |
| **Account Track** | `KMSection=true`, `SectionName`, `SectionKey` | `@PJL SET KMSECTIONNAME = "<account_name>"`<br>`@PJL SET KMSECTIONKEY2 = "<encrypted_password>"` |
| **Cert Server Type** | `CertServerType=None\|Number\|DeviceNumber` | `@PJL SET KMCERTSERVTYPE = NONE\|NUMBER` |

> **Important Password Encoding Detail:**
> In `FilterCustomize.plist`, password keys (`UserKey`, `SectionKey`, `SecureKey`, `UserPublicKey`, etc.) are listed in `JobTicketAesType`, meaning Konica Minolta's macOS PDE AES-encrypts the password before putting it into `KMUSERKEY2` / `KMSECTIONKEY2` / `HOLDKEY2` (note the `2` suffix).
>
> Many bizhub controllers also accept **plaintext** legacy PJL keys (`@PJL SET KMUSERKEY = "..."` and `@PJL SET KMSECTIONKEY = "..."`, without the `2` suffix) when sent directly over TCP port `9100` or LPD `515` — **unless** the school administrator enabled *"Prohibit Unencrypted Password"* / Enhanced Security Mode on the C458. Test a single-page job directly against `192.168.48.255:9100` first to verify whether plaintext `KMUSERKEY` / `KMSECTIONKEY` is accepted.

---

## 6. Key CUPS / PPD Options for `KONICA_MINOLTA_bizhub_C458`

If your app submits jobs via CUPS (`lp` / `libcups` / `NSPrintOperation`), the installed PPD exposes these options:

- **Color (`SelectColor`):** `Color` (Auto Color), `ColorFixed` (Full Color), `Grayscale` (Gray Scale)
- **Duplex (`KMDuplex`):** `Single` (1-Sided), `Double` (2-Sided), `Booklet`
- **Binding (`Binding`):** `LeftBinding`, `RightBinding`, `TopBinding`
- **Paper Size (`PageSize`):** `A4JIS` (default), `A3`, `Letter`, `Legal`, etc.
- **Collate (`KMCollate`):** `True` / `False`
- **Offset (`Offset`):** `True` / `False`
- **Staple (`StapleOption`):** `None`, `1StapleLeft`, `1StapleZeroLeft`, `1StapleRight`, `2Staples` *(requires finisher hardware)*
- **Punch (`PunchOption`):** `None`, `2holes`, `3holes`, `4holes` *(requires punch unit)*
- **Output Method (`OutputMethod`):** `Off`, `AuthPrint`, `Secure`, `ProofMode`, `Store`, `StorePrint`

---

## 7. Architecture Options for Your Wrapper App

1. **Direct Raw PJL + PDF/PostScript over TCP `9100` (Cross-platform, Zero Driver Dependency)**
   - Connect via raw TCP socket to `192.168.48.255:9100` (or LPD `515`).
   - Send `<ESC>%-12345X@PJL JOB` + auth/layout PJL headers + `@PJL ENTER LANGUAGE = PDF` (or `POSTSCRIPT`) + raw PDF bytes + `<ESC>%-12345X@PJL EOJ<ESC>%-12345X`.
   - **Pros:** Works on macOS/Windows/Linux/web backend without installing the Konica Minolta driver on every teacher's MacBook; supports direct PDF submission (up to 64 MB).
   - **Test needed:** Verify whether this bizhub accepts plaintext `KMUSERKEY` / `KMSECTIONKEY` or requires Konica Minolta's AES-encrypted `KMUSERKEY2` / `KMSECTIONKEY2` (you can capture a sample job sent via the installed macOS driver by printing to a file/dummy socket listener to inspect the exact PJL header bytes the printer expects).

2. **CUPS CLI / `libcups` Wrapper (macOS with Driver Installed)**
   - Invoke `lp -d KONICA_MINOLTA_bizhub_C458 -o SelectColor=Grayscale -o KMDuplex=Double ... <file.pdf>` (or pass a pre-saved macOS Print Preset / encrypted `UserKey`/`SectionKey` options from `~/Library/Preferences/com.apple.print.custompresets.forprinter.KONICA_MINOLTA_bizhub_C458.plist`).
   - **Pros:** Automatically uses Konica Minolta's `psToKMC759PS` filter and exact driver encryption.
   - **Cons:** Requires the Konica Minolta driver `.pkg` to be installed on each Mac.

3. **Native macOS App (`NSPrintOperation` / `PMPrintSettings`)**
   - Load or present the system print settings for `KONICA_MINOLTA_bizhub_C458`, letting macOS's installed Konica Minolta PDE handle encryption and credential storage in the print preset.

4. **Live Status & Preflight Check (Recommended in Any Approach)**
   - Before submitting a job, send an IPP `Get-Printer-Attributes` request (`POST http://192.168.48.255:631/ipp` with `Content-Type: application/ipp`) to display live toner levels, paper tray status, and active alerts (e.g., `Toner Empty Yellow`, `Low Paper Tray1`, `Stopped`) inside your app UI.
