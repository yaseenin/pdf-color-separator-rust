"""
PDF Color Splitter & Smart Printer — v4.0
=========================================
v4 fixes & additions:
  ✓ FIXED drag-and-drop (grab_set/release so ButtonRelease always fires)
  + Recent Files dropdown (last 8, persisted to ~/.pdf_splitter_config.json)
  + Select by Range — type "1-5, 10, 20-25" in panel box → Go
  + Sensitivity Presets — Loose / Normal / Strict one-click buttons
  + Cancel Analysis button (stops mid-load)
  + F1 Keyboard Shortcuts popup
  + Empty-state placeholder when no PDF loaded
  + Settings saved/restored between sessions

Requirements:  pip install pymupdf Pillow
Windows bonus: pip install pywin32 tkinterdnd2
              (tkinterdnd2 enables drag-and-drop of PDF files from Explorer)
"""

import tkinter as tk
from tkinter import ttk, filedialog, messagebox, simpledialog
import threading, os, sys, platform, subprocess, json, queue, tempfile, copy

MISSING = []
try:    import fitz
except: MISSING.append("pymupdf")
try:    from PIL import Image, ImageTk, ImageDraw
except: MISSING.append("Pillow")

if MISSING:
    _r = tk.Tk(); _r.withdraw()
    messagebox.showerror("Missing Dependencies", f"Install:\n\n  pip install {' '.join(MISSING)}")
    sys.exit(1)

# Optional imports - delay to speed up startup
HAS_WIN32 = False
HAS_DND = False
DND_FILES = None

def _lazy_import_win32():
    """Import win32 modules only when needed"""
    global HAS_WIN32
    try:
        import win32print, win32api
        HAS_WIN32 = True
        return win32print, win32api
    except:
        return None, None

def _lazy_import_dnd():
    """Import drag-and-drop only when needed"""
    global HAS_DND
    try:
        from tkinterdnd2 import TkinterDnD, DND_FILES
        HAS_DND = True
        return TkinterDnD, DND_FILES
    except ImportError:
        return None, None

_TkinterDnD, DND_FILES = _lazy_import_dnd()


# ══════════════════════════════════════════════════════════════════════════════
#  CONSTANTS
# ══════════════════════════════════════════════════════════════════════════════

# Default settings
DEFAULT_SETTINGS = {
    "print_dpi": 300,                    # Print resolution
    "cleanup_delay": 45,                 # Temp file cleanup delay (seconds)
    "detection_quality": 0.3,            # Page detection quality (0.1-1.0, lower=faster)
    "preview_quality": 1.5,              # Preview rendering quality multiplier
    "default_paper": "A4 (210×297mm)",   # Default paper size
    "default_orientation": "Portrait",    # Default orientation
    "default_scale": "Fit to Page",      # Default scale mode
    "grayscale_bw": True,                # Force grayscale on B/W prints
    "auto_save_settings": True,          # Auto-save print settings
    # Pricing settings
    "color_price": 15.0,                 # Price per color page (rs)
    "bw_price_first_10": 3.0,           # Price per B/W page for first 10 pages (rs)
    "bw_price_after_10": 2.0,           # Price per B/W page after 10 pages (rs)
    "active_price_mode": "Regular Paper", # Currently active price mode
    "price_modes": {                     # Multiple price presets
        "Regular Paper": {
            "color_price": 15.0,
            "bw_price_first_10": 3.0,
            "bw_price_after_10": 2.0,
        },
        "Specialty Paper": {
            "color_price": 25.0,
            "bw_price_first_10": 5.0,
            "bw_price_after_10": 4.0,
        },
        "Photo Paper": {
            "color_price": 35.0,
            "bw_price_first_10": 8.0,
            "bw_price_after_10": 7.0,
        },
    },
    # Binding settings
    "binding_enabled": False,            # Enable binding cost calculation
    "default_binding": "None",           # Default binding type
    "binding_types": {                   # Binding costs by type and page range
        "None": {"1-50": 0, "51-100": 0, "101-150": 0, "151-200": 0, "201-250": 0},
        "Soft Binding": {"1-50": 50, "51-100": 75, "101-150": 100, "151-200": 125, "201-250": 150},
        "Spiral Binding": {"1-50": 60, "51-100": 90, "101-150": 120, "151-200": 150, "201-250": 180},
        "Hard Binding": {"1-50": 100, "51-100": 150, "101-150": 200, "151-200": 250, "201-250": 300},
        "Perfect Binding": {"1-50": 80, "51-100": 120, "101-150": 160, "151-200": 200, "201-250": 240},
    }
}

ZOOM_LEVELS = {
    "XS": ( 90, 120, 4),
    "S":  (120, 160, 3),
    "M":  (150, 200, 3),
    "L":  (200, 265, 2),
    "XL": (260, 345, 2),
}
DEFAULT_ZOOM    = "M"
BASE_W, BASE_H  = 150, 200
THUMB_PAD       = 8
CONFIG_FILE     = os.path.join(os.path.expanduser("~"), ".pdf_splitter_v4.json")
MAX_RECENT      = 8

SENS_PRESETS = {
    "Loose":  (0.06, 0.2),
    "Normal": (0.12, 0.5),
    "Strict": (0.22, 1.5),
    "Chart":  (0.04, 0.08),  # Highly sensitive for small diagrams, thin blue bars, or subtle colored charts
}

C = {
    # ─ Acrobat Reader DC — faithful palette ────────────────────────────────
    "bg":           "#797979",   # outer window (Acrobat medium grey)
    "canvas_bg":    "#797979",   # scrollable canvas behind thumb cards
    "panel_bg":     "#ffffff",   # card / panel surface (white)
    "panel_border": "#d0d0d0",
    "center_bg":    "#f2f2f2",   # tools column background
    "hdr_bg":       "#2d2d2d",   # top toolbar charcoal
    "tb2_bg":       "#f0f0f0",   # secondary toolbar light grey
    "status_bg":    "#f0f0f0",
    # Panel sub-headers
    "phdr_color":   "#fff5f5",
    "phdr_bw":      "#f5f5ff",
    "phdr_accent_c":"#cc0000",   # red left bar — color panel
    "phdr_accent_b":"#1473e6",   # blue left bar — B/W panel
    # Accents
    "col_acc":      "#cc0000",   # Adobe red
    "bw_acc":       "#1473e6",   # Acrobat blue
    # Buttons (light theme — flat)
    "btn":          "#e4e4e4",
    "btn_hov":      "#d4d4d4",
    "btn_act":      "#c2c2c2",
    # Text
    "fg":           "#1a1a1a",
    "fg_dim":       "#6e6e6e",
    "fg_inv":       "#ffffff",
    # Selection (Acrobat selection blue)
    "sel_bg":       "#cce0ff",
    "sel_bdr":      "#1473e6",
    # Thumbnails
    "th_bg":        "#ffffff",
    "th_bdr":       "#cccccc",
    "th_shadow":    "#b0b0b0",
    # Misc
    "green":        "#1a7a00",
    "yellow":       "#b06000",
    "sep":          "#d4d4d4",
    "bar_bg":       "#e8e8e8",
    "empty_fg":     "#aaaaaa",
    "drag_hi":      "#d8eaff",
    "drop_glow":    "#b8d4ff",
    "badge_col":    "#cc0000",
    "badge_bw":     "#1473e6",
}

# Font stack: prefer Segoe UI (Windows/Acrobat), fall back to system sans-serif
import tkinter as _tk_font_check
def _best_font(size, *styles):
    """Pick the first available font from a preferred list."""
    try:
        import tkinter.font as tkfont
        avail = tkfont.families()
        for f in ("Segoe UI", "Arial", "Helvetica", "TkDefaultFont"):
            if f in avail or f.startswith("Tk"):
                return (f, size) + styles
    except Exception:
        pass
    return ("Arial", size) + styles

FH  = _best_font(10, "bold")   # panel header
FB  = _best_font( 9)           # body
FS  = _best_font( 8)           # small
FBT = _best_font( 9, "bold")   # bold body
FBG = _best_font(13, "bold")   # big/dialog header
FT  = _best_font( 8)           # tiny

PAPER_SIZES = {
    "Letter (8.5×11\")":      (8.5,  11.0),
    "Legal (8.5×14\")":       (8.5,  14.0),
    "Tabloid (11×17\")":      (11.0, 17.0),
    "A3 (297×420mm)":         (11.69,16.54),
    "A4 (210×297mm)":         (8.27, 11.69),
    "A5 (148×210mm)":         (5.83,  8.27),
    "A6 (105×148mm)":         (4.13,  5.83),
    "B4 (257×364mm)":         (10.12,14.33),
    "B5 (176×250mm)":         (6.93,  9.84),
    "Executive (7.25×10.5\")":(7.25, 10.5),
    "Statement (5.5×8.5\")":  (5.5,   8.5),
    "Custom...":               None,
}

# ══════════════════════════════════════════════════════════════════════════════
#  UTILITIES
# ══════════════════════════════════════════════════════════════════════════════

def detect_color(page, sat=0.12, px=0.005, step=4, quality=0.3):
    pix = page.get_pixmap(matrix=fitz.Matrix(quality, quality))
    s, w, h, n = pix.samples, pix.width, pix.height, pix.n
    if n < 3: return False, 0.0, 0.0
    cp = tot = ink_pixels = 0
    for y in range(0, h, step):
        for x in range(0, w, step):
            i = (y*w+x)*n
            if i+2 >= len(s): continue
            r, g, b = s[i], s[i+1], s[i+2]
            mx = max(r,g,b)
            # Color detection
            if (mx - min(r,g,b)) / max(mx,1) > sat and mx > 15: cp += 1
            # Ink coverage: any pixel that's not white (< 240 brightness)
            avg_brightness = (r + g + b) / 3
            if avg_brightness < 240: ink_pixels += 1
            tot += 1
    if not tot: return False, 0.0, 0.0
    color_ratio = cp / tot
    ink_ratio = ink_pixels / tot
    return color_ratio > px, round(color_ratio*100, 1), round(ink_ratio*100, 1)


def make_thumb(page, tw=BASE_W, th=BASE_H, rot=0):
    r = page.rect
    sc = min(tw/r.width, th/r.height) if r.width and r.height else 1
    pix = page.get_pixmap(matrix=fitz.Matrix(sc,sc), alpha=False)
    img = Image.frombytes("RGB", [pix.width, pix.height], pix.samples)
    if rot: img = img.rotate(-rot, expand=True)
    return img


def compose_badge(pil, is_color, pct, rot, tw, th, ink_cov=0):
    img = pil.copy()
    if rot: img = img.rotate(-rot, expand=True)
    # FIT TO FRAME: Scale to fill the thumbnail frame properly
    img_w, img_h = img.size
    scale_w = tw / img_w
    scale_h = (th - 28) / img_h  # More space for two bars
    scale = min(scale_w, scale_h)  # Maintain aspect ratio
    new_w = int(img_w * scale)
    new_h = int(img_h * scale)
    img = img.resize((new_w, new_h), Image.LANCZOS)
    
    bg = _hex(C["th_bg"]); bar_bg = _hex(C["bar_bg"])
    acc = _hex(C["col_acc"] if is_color else C["bw_acc"])
    cv = Image.new("RGB", (tw, th), bg)
    cv.paste(img, ((tw-new_w)//2, (th-28-new_h)//2))
    d = ImageDraw.Draw(cv)
    
    # Color percentage bar (top bar)
    by1 = th-24
    d.rectangle([4, by1, tw-4, by1+5], fill=bar_bg)
    fw = int((tw-8)*min(pct,100)/100)
    if fw: d.rectangle([4, by1, 4+fw, by1+5], fill=acc)
    
    # Ink coverage bar (bottom bar)
    by2 = th-14
    d.rectangle([4, by2, tw-4, by2+5], fill=bar_bg)
    fw_ink = int((tw-8)*min(ink_cov,100)/100)
    if fw_ink: d.rectangle([4, by2, 4+fw_ink, by2+5], fill=_hex("#6e6e6e"))  # Grey for ink
    
    # Labels
    try:
        from PIL import ImageFont
        # Try to use a small font for labels - but fall back gracefully
        d.text((5, by1-10), f"C:{pct:.0f}%", fill=_hex(C["fg_dim"]))
        d.text((5, by2-10), f"I:{ink_cov:.0f}%", fill=_hex(C["fg_dim"]))
    except:
        pass  # If font fails, skip labels
    
    if rot: d.text((tw-40, by1-10), f"↻{rot}°", fill=_hex(C["yellow"]))
    return cv


def _hex(h): return tuple(int(h.lstrip("#")[i:i+2],16) for i in (0,2,4))


def ranges_str(pnums):
    if not pnums: return "No pages"
    ns = sorted(set(n+1 for n in pnums))
    parts=[]; s=e=ns[0]
    for n in ns[1:]:
        if n==e+1: e=n
        else: parts.append(str(s) if s==e else f"{s}-{e}"); s=e=n
    parts.append(str(s) if s==e else f"{s}-{e}")
    return ", ".join(parts)


def parse_ranges(text, maxp):
    res = set()
    for part in text.replace(" ","").split(","):
        try:
            if "-" in part:
                a,b = part.split("-",1)
                for n in range(int(a), int(b)+1):
                    if 1<=n<=maxp: res.add(n-1)
            else:
                n=int(part)
                if 1<=n<=maxp: res.add(n-1)
        except: pass
    return res


def get_printers():
    printers=[]
    win32print, win32api = _lazy_import_win32()
    if win32print:
        try:
            for p in win32print.EnumPrinters(win32print.PRINTER_ENUM_LOCAL|win32print.PRINTER_ENUM_CONNECTIONS):
                printers.append(p[2])
        except:
            pass
    else:
        try:
            r=subprocess.run(["lpstat","-p"],capture_output=True,text=True,timeout=5)
            for ln in r.stdout.splitlines():
                if ln.startswith("printer "): printers.append(ln.split()[1])
        except: pass
    return printers or ["Default Printer"]


def calculate_binding_cost(total_pages, binding_type, binding_settings):
    """Calculate binding cost based on total pages and binding type"""
    if binding_type == "None" or not binding_settings:
        return 0
    
    binding_types = binding_settings.get("binding_types", {})
    if binding_type not in binding_types:
        return 0
    
    prices = binding_types[binding_type]
    
    # Determine which price range to use
    if total_pages <= 50:
        return prices.get("1-50", 0)
    elif total_pages <= 100:
        return prices.get("51-100", 0)
    elif total_pages <= 150:
        return prices.get("101-150", 0)
    elif total_pages <= 200:
        return prices.get("151-200", 0)
    else:  # 201+
        return prices.get("201-250", 0)



# ── Config ────────────────────────────────────────────────────────────────────

def load_cfg():
    """Load config from primary or fallback location"""
    global CONFIG_FILE
    
    # Try primary location first
    try:
        with open(CONFIG_FILE) as f: 
            cfg = json.load(f)
            # Merge with defaults for any missing settings
            if "settings" not in cfg:
                cfg["settings"] = DEFAULT_SETTINGS.copy()
            else:
                # Add any new default settings that don't exist
                for key, value in DEFAULT_SETTINGS.items():
                    if key not in cfg["settings"]:
                        cfg["settings"][key] = value
            return cfg
    except FileNotFoundError:
        # Try fallback location in AppData
        try:
            fallback_file = os.path.join(os.getenv('APPDATA', ''), 'PDFColorSplitter', 'config.json')
            if os.path.exists(fallback_file):
                with open(fallback_file) as f:
                    cfg = json.load(f)
                    CONFIG_FILE = fallback_file  # Update global to use fallback
                    
                    # Merge with defaults
                    if "settings" not in cfg:
                        cfg["settings"] = DEFAULT_SETTINGS.copy()
                    else:
                        for key, value in DEFAULT_SETTINGS.items():
                            if key not in cfg["settings"]:
                                cfg["settings"][key] = value
                    return cfg
        except:
            pass
    except:
        pass
    
    # Return defaults if both locations fail
    return {
        "recent": [], 
        "sat": 0.12, 
        "px": 0.5,
        "settings": DEFAULT_SETTINGS.copy()
    }

def save_cfg(c):
    """Save config with fallback locations and error handling"""
    global CONFIG_FILE
    
    # Try primary location (user home directory)
    try:
        # Ensure directory exists
        config_dir = os.path.dirname(CONFIG_FILE)
        if config_dir and not os.path.exists(config_dir):
            os.makedirs(config_dir, exist_ok=True)
        
        with open(CONFIG_FILE, "w") as f: 
            json.dump(c, f, indent=2)
        return True
    except Exception as e:
        # Try fallback location in AppData
        try:
            fallback_dir = os.path.join(os.getenv('APPDATA', ''), 'PDFColorSplitter')
            os.makedirs(fallback_dir, exist_ok=True)
            fallback_file = os.path.join(fallback_dir, 'config.json')
            
            with open(fallback_file, "w") as f:
                json.dump(c, f, indent=2)
            
            # Update global CONFIG_FILE for future saves
            CONFIG_FILE = fallback_file
            return True
        except:
            # Last resort: show error to user
            print(f"ERROR: Cannot save config! Tried {CONFIG_FILE} and fallback.")
            print(f"Error: {str(e)}")
            return False

def push_recent(path):
    c=load_cfg(); r=[p for p in c.get("recent",[]) if p!=path]
    r.insert(0,path); c["recent"]=r[:MAX_RECENT]; save_cfg(c)


# ══════════════════════════════════════════════════════════════════════════════
#  TOOLTIP
# ══════════════════════════════════════════════════════════════════════════════

class ToolTip:
    """Cream/white Windows-style tooltip with hover delay."""
    _DELAY = 550
    def __init__(self, w, text):
        self.w=w; self.text=text; self.tip=None; self._job=None
        w.bind("<Enter>",  self._sched, add="+")
        w.bind("<Leave>",  self.hide,   add="+")
        w.bind("<Button>", self.hide,   add="+")
    def _sched(self, e=None):
        self.hide()
        self._job = self.w.after(self._DELAY, self.show)
    def show(self, e=None):
        if self.tip: return
        x = self.w.winfo_rootx() + 14
        y = self.w.winfo_rooty() + self.w.winfo_height() + 4
        self.tip = tk.Toplevel(self.w)
        self.tip.wm_overrideredirect(True)
        self.tip.wm_geometry(f"+{x}+{y}")
        self.tip.wm_attributes("-topmost", True)
        outer = tk.Frame(self.tip, bg="#999999", padx=1, pady=1)
        outer.pack()
        tk.Label(outer, text=self.text, font=FS,
                  bg="#fffef0", fg="#111111",
                  padx=8, pady=4, justify="left").pack()
    def hide(self, e=None):
        if self._job: self.w.after_cancel(self._job); self._job=None
        if self.tip:  self.tip.destroy(); self.tip=None


# ══════════════════════════════════════════════════════════════════════════════
#  PAGE THUMBNAIL  (grid mode)
# ══════════════════════════════════════════════════════════════════════════════

class PageThumb(tk.Frame):
    """
    DnD fix: grab_set() at drag start routes ALL mouse events (including
    ButtonRelease-1) to this widget, even when the cursor is over another
    window.  grab_release() in _on_release restores normal routing.
    The ghost Toplevel is NOT set topmost, which was the original cause of
    the event-stealing on Windows.
    """
    _drag_src   = None   # source ThumbPanel
    _drag_pages = []     # page numbers being dragged
    _ghost      = None   # Toplevel ghost window

    def __init__(self, parent, page_num, pil, is_color, pct, rot,
                 on_sel, on_dbl, panel=None, ink_cov=0, **kw):
        super().__init__(parent, bg=C["th_bg"],
                         highlightthickness=1, highlightbackground=C["th_bdr"],
                         cursor="hand2", **kw)
        self.page_num=page_num; self.is_color=is_color; self.pct=pct
        self.rot=rot; self.selected=False; self.ink_cov=ink_cov
        self.on_sel=on_sel; self.on_dbl=on_dbl; self.panel=panel
        self._px=self._py=0; self._dragging=False
        self._build(pil); self._setup_binds()

    def _tw_th(self):
        if self.panel and hasattr(self.panel,"zoom_key"):
            tw,th,_=ZOOM_LEVELS[self.panel.zoom_key]
        else: tw,th=BASE_W,BASE_H
        return tw,th

    def _build(self, pil):
        tw,th=self._tw_th()
        comp=compose_badge(pil,self.is_color,self.pct,self.rot,tw,th,self.ink_cov)
        self._photo=ImageTk.PhotoImage(comp); self._pil=pil
        self.img_lbl=tk.Label(self,image=self._photo,bg=C["th_bg"],cursor="fleur")
        self.img_lbl.pack(padx=3,pady=(5,2))
        acc=C["col_acc"] if self.is_color else C["bw_acc"]
        dot="●" if self.is_color else "○"
        self.pg_lbl=tk.Label(self,text=f"{dot} Pg {self.page_num+1}  C:{self.pct:.0f}% I:{self.ink_cov:.0f}%",
                              font=FT,fg=acc,bg=C["th_bg"],cursor="hand2")
        self.pg_lbl.pack(pady=(0,4))

    def _setup_binds(self):
        for w in (self,self.img_lbl,self.pg_lbl):
            w.bind("<Button-1>",        self._press)
            w.bind("<Double-Button-1>", lambda e: self.on_dbl(self))
            w.bind("<B1-Motion>",       self._motion)
            w.bind("<ButtonRelease-1>", self._release)
            w.bind("<Button-3>",        self._ctx)
            w.bind("<MouseWheel>",      self._scroll)
            w.bind("<Button-4>",        self._scroll)
            w.bind("<Button-5>",        self._scroll)
            w.bind("<Enter>",           self._hover_in)
            w.bind("<Leave>",           self._hover_out)
        self._tip = None

    def _hover_in(self, e):
        kind = "Color" if self.is_color else "B/W"
        rot_txt = f"  \u21bb{self.rot}\u00b0" if self.rot else ""
        msg = (f"Page {self.page_num+1}  \u2022  {kind}  \u2022  {self.pct:.1f}% color{rot_txt}\n"
               "Double-click: preview   Right-click: options   Drag: move")
        x = self.winfo_rootx() + self.winfo_width()//2
        y = self.winfo_rooty() + self.winfo_height() + 4
        if self._tip: self._tip.destroy()
        self._tip = tk.Toplevel(self)
        self._tip.wm_overrideredirect(True)
        self._tip.wm_geometry(f"+{x}+{y}")
        self._tip.wm_attributes("-topmost", True)
        outer2 = tk.Frame(self._tip, bg="#999999", padx=1, pady=1); outer2.pack()
        tk.Label(outer2, text=msg, font=FS, bg="#fffef0", fg="#111111",
                  padx=8, pady=4, justify="left").pack()

    def _hover_out(self, e):
        if self._tip:
            self._tip.destroy()
            self._tip = None

    # ── click ─────────────────────────────────────────────────────────────────

    def _press(self, e):
        self._px,self._py=e.x_root,e.y_root; self._dragging=False
        self.on_sel(self, bool(e.state&0x4), bool(e.state&0x1))

    # ── drag ─────────────────────────────────────────────────────────────────
    # Strategy: grab_set() on the GHOST Toplevel.
    # A real OS-level window grab always works on Windows — unlike grab on a
    # Frame embedded inside a Canvas create_window, which silently fails.
    # All B1-Motion and ButtonRelease events are redirected to the ghost,
    # giving us reliable x_root/y_root for glow and drop detection.

    def _motion(self, e):
        if not self._dragging:
            if abs(e.x_root-self._px)<8 and abs(e.y_root-self._py)<8: return
            self._dragging=True; self._begin_drag()
        # motion during drag is now handled by the ghost bindings

    def _begin_drag(self):
        if not self.panel: return
        sel  = self.panel.get_selected_page_nums()
        pages= sel if self.page_num in sel else [self.page_num]
        PageThumb._drag_src   = self.panel
        PageThumb._drag_pages = pages
        self.configure(cursor="fleur")

        # ── Build ghost Toplevel ──────────────────────────────────────────
        n    = len(pages)
        icon = "🎨" if self.is_color else "◑"
        g = tk.Toplevel(self)
        g.overrideredirect(True)
        g.configure(bg=C["sel_bg"])
        g.attributes("-alpha", 0.88)
        tk.Label(g, text=f"  {icon}  {n} page{'s' if n>1 else ''}  ",
                  font=FBT, fg=C["fg"], bg=C["sel_bg"], padx=10, pady=8).pack()
        g.geometry(f"+{self._px+18}+{self._py+10}")
        PageThumb._ghost = g

        # ── Grab the ghost — this ALWAYS works on Windows ─────────────────
        # Binding BEFORE grab_set so the handlers are registered first.
        g.bind("<B1-Motion>",       self._ghost_motion)
        g.bind("<ButtonRelease-1>", self._ghost_release)
        g.grab_set()   # redirects ALL pointer events to this Toplevel

    def _ghost_motion(self, e):
        """Fires on the ghost window during drag (grab guarantees this)."""
        rx, ry = e.x_root, e.y_root
        # Move ghost
        if PageThumb._ghost:
            try: PageThumb._ghost.geometry(f"+{rx+18}+{ry+10}")
            except: pass
        # Glow drop targets
        app = self.panel.app if self.panel else None
        if not app: return
        for p in [app.color_panel, app.bw_panel]:
            try:
                inside = (p.winfo_rootx() <= rx <= p.winfo_rootx()+p.winfo_width() and
                          p.winfo_rooty() <= ry <= p.winfo_rooty()+p.winfo_height())
                if inside and p is not PageThumb._drag_src:
                    p.configure(bg=C["drop_glow"], highlightbackground=C["sel_bdr"], highlightthickness=3)
                    p.canvas.configure(bg=C["drop_glow"])
                else:
                    p.configure(bg=C["panel_bg"], highlightbackground=C["panel_border"], highlightthickness=1)
                    p.canvas.configure(bg=C["canvas_bg"])
            except: pass

    def _ghost_release(self, e):
        """Fires on the ghost window on mouse-up (grab guarantees this)."""
        rx, ry = e.x_root, e.y_root
        self._dragging = False
        self.configure(cursor="hand2")

        # Destroy ghost (releases grab automatically)
        if PageThumb._ghost:
            try: PageThumb._ghost.destroy()
            except: pass
            PageThumb._ghost = None

        app = self.panel.app if self.panel else None
        # Reset panel glow
        if app:
            for p in [app.color_panel, app.bw_panel]:
                try:
                    p.configure(bg=C["panel_bg"], highlightbackground=C["panel_border"], highlightthickness=1)
                    p.canvas.configure(bg=C["canvas_bg"])
                except: pass

        src   = PageThumb._drag_src
        pages = PageThumb._drag_pages[:]
        PageThumb._drag_src   = None
        PageThumb._drag_pages = []
        if not src or not app: return

        # Find drop target
        target = None
        for p in [app.color_panel, app.bw_panel]:
            try:
                if (p.winfo_rootx() <= rx <= p.winfo_rootx()+p.winfo_width() and
                        p.winfo_rooty() <= ry <= p.winfo_rooty()+p.winfo_height()):
                    target = p; break
            except: pass

        if target and target is not src:
            d = "color_to_bw" if src.panel_type=="color" else "bw_to_color"
            app.move_pages(pages, d)
        else:
            app._status("Drag cancelled — drop over the other panel to move pages")

    def _release(self, e):
        pass  # handled by _ghost_release via ghost grab

    # ── context menu ─────────────────────────────────────────────────────────

    def _ctx(self, e):
        if not self.selected: self.on_sel(self,False,False)
        app=self.panel.app if self.panel else None
        m=tk.Menu(self,tearoff=0,bg=C["panel_bg"],fg=C["fg"],
                   activebackground=C["sel_bg"],activeforeground=C["fg"],
                   font=FB,bd=0)
        m.add_command(label="👁  Preview",         command=lambda:self.on_dbl(self))
        m.add_separator()
        if self.is_color: m.add_command(label="→  Move to B/W",   command=lambda:app and app.sel_to_bw())
        else:             m.add_command(label="←  Move to Color", command=lambda:app and app.sel_to_color())
        m.add_separator()
        m.add_command(label="↻  Rotate +90° CW",  command=lambda:app and app.rotate_sel(90))
        m.add_command(label="↺  Rotate -90° CCW", command=lambda:app and app.rotate_sel(-90))
        m.add_command(label="↕  Rotate 180°",     command=lambda:app and app.rotate_sel(180))
        m.add_command(label="⟲  Reset Rotation",  command=lambda:app and app.rotate_sel(0,reset=True))
        m.add_separator()
        m.add_command(label="🗑  Delete Selected", command=lambda:app and app._delete_selected())
        m.add_separator()
        m.add_command(label="✓  Select All",  command=lambda:self.panel and self.panel.select_all())
        m.add_command(label="✕  Deselect",    command=lambda:self.panel and self.panel.deselect_all())
        m.tk_popup(e.x_root,e.y_root)

    def _scroll(self, e):
        if self.panel: self.panel._mwheel(e)

    def set_selected(self, val):
        self.selected=val
        bg=C["sel_bg"] if val else C["th_bg"]
        bd=C["sel_bdr"] if val else C["th_bdr"]
        self.configure(bg=bg,highlightbackground=bd)
        self.img_lbl.configure(bg=bg); self.pg_lbl.configure(bg=bg)


# ══════════════════════════════════════════════════════════════════════════════
#  LIST ROW
# ══════════════════════════════════════════════════════════════════════════════

class ListRow(tk.Frame):
    def __init__(self, parent, page_num, pil, is_color, pct, rot,
                 on_sel, on_dbl, panel=None, ink_cov=0, **kw):
        super().__init__(parent,bg=C["th_bg"],highlightthickness=1,
                         highlightbackground=C["th_bdr"],cursor="hand2",**kw)
        self.page_num=page_num; self.is_color=is_color; self.pct=pct
        self.rot=rot; self.selected=False; self.ink_cov=ink_cov
        self.on_sel=on_sel; self.on_dbl=on_dbl; self.panel=panel
        self._build(pil)
        for w in list(self.winfo_children())+[self]:
            w.bind("<Button-1>",        lambda e:self._click(e))
            w.bind("<Double-Button-1>", lambda e:self.on_dbl(self))
            w.bind("<Button-3>",        self._ctx)
            w.bind("<MouseWheel>",      self._scroll)
            w.bind("<Button-4>",        self._scroll)
            w.bind("<Button-5>",        self._scroll)

    def _build(self,pil):
        m=pil.copy(); m.thumbnail((48,64),Image.LANCZOS)
        if self.rot: m=m.rotate(-self.rot,expand=True)
        self._photo=ImageTk.PhotoImage(m)
        tk.Label(self,image=self._photo,bg=C["th_bg"]).pack(side="left",padx=(6,4),pady=4)
        info=tk.Frame(self,bg=C["th_bg"]); info.pack(side="left",fill="x",expand=True)
        acc=C["col_acc"] if self.is_color else C["bw_acc"]
        dot="●" if self.is_color else "○"
        rot_s=f"  ↻{self.rot}°" if self.rot else ""
        tk.Label(info,text=f"{dot}  Page {self.page_num+1}{rot_s}",
                  font=FB,fg=acc,bg=C["th_bg"],anchor="w").pack(fill="x",padx=4,pady=(6,1))
        bf=tk.Frame(info,bg=C["th_bg"]); bf.pack(fill="x",padx=4,pady=(0,2))
        tk.Label(bf,text=f"C:{self.pct:.1f}% I:{self.ink_cov:.1f}%",font=FT,fg=C["fg_dim"],bg=C["th_bg"]).pack(side="left")
        bc=tk.Canvas(bf,height=6,bg=C["bar_bg"],highlightthickness=0,width=80); bc.pack(side="left",padx=6,pady=2)
        fw=int(80*min(self.pct,100)/100)
        if fw: bc.create_rectangle(0,0,fw,6,fill=acc,outline="")

    def _click(self,e): self.on_sel(self,bool(e.state&0x4),bool(e.state&0x1))

    def _ctx(self,e):
        app=self.panel.app if self.panel else None
        m=tk.Menu(self,tearoff=0,bg=C["panel_bg"],fg=C["fg"],
                   activebackground=C["sel_bg"],activeforeground=C["fg"],font=FB,bd=0)
        m.add_command(label="👁  Preview",       command=lambda:self.on_dbl(self))
        m.add_separator()
        if self.is_color: m.add_command(label="→ Move to B/W",   command=lambda:app and app.sel_to_bw())
        else:             m.add_command(label="← Move to Color", command=lambda:app and app.sel_to_color())
        m.add_separator()
        m.add_command(label="↻ Rotate +90°",  command=lambda:app and app.rotate_sel(90))
        m.add_command(label="↺ Rotate -90°",  command=lambda:app and app.rotate_sel(-90))
        m.add_command(label="⟲ Reset",        command=lambda:app and app.rotate_sel(0,reset=True))
        m.add_separator()
        m.add_command(label="🗑 Delete Selected", command=lambda:app and app._delete_selected())
        m.tk_popup(e.x_root,e.y_root)

    def _scroll(self,e):
        if self.panel: self.panel._mwheel(e)

    def set_selected(self,val):
        self.selected=val
        bg=C["sel_bg"] if val else C["th_bg"]; bd=C["sel_bdr"] if val else C["th_bdr"]
        self.configure(bg=bg,highlightbackground=bd)
        for w in self.winfo_children():
            try: w.configure(bg=bg)
            except: pass


# ══════════════════════════════════════════════════════════════════════════════
#  THUMB PANEL
# ══════════════════════════════════════════════════════════════════════════════

class ThumbPanel(tk.Frame):
    def __init__(self,parent,panel_type,app,**kw):
        super().__init__(parent,bg=C["panel_bg"],highlightthickness=1,
                         highlightbackground=C["panel_border"],**kw)
        self.panel_type=panel_type; self.app=app
        self.thumbs=[]; self.selected=set(); self._last=None
        self._cache={}; self.zoom_key=DEFAULT_ZOOM; self.view_mode="grid"
        self._total=0; self._build()

    def _build(self):
        is_col  = self.panel_type == "color"
        acc     = C["phdr_accent_c"] if is_col else C["phdr_accent_b"]
        lbl     = "COLOR PAGES"       if is_col else "BLACK & WHITE PAGES"

        # ── Header — Acrobat-style: white + coloured top strip ─────────────
        tk.Frame(self, height=3, bg=acc).pack(fill="x")
        hdr = tk.Frame(self, bg="white", height=38)
        hdr.pack(fill="x"); hdr.pack_propagate(False)
        icon_lbl = "🎨" if is_col else "◑"
        tk.Label(hdr, text=icon_lbl, font=_best_font(11),
                  fg=acc, bg="white").pack(side="left", padx=(10,2), pady=6)
        tk.Label(hdr, text=lbl, font=FH, fg=C["fg"],
                  bg="white").pack(side="left", padx=(0,4), pady=6)
        
        # Page count and price in a frame
        info_frame = tk.Frame(hdr, bg="white")
        info_frame.pack(side="right", padx=10)
        
        self.count_lbl = tk.Label(info_frame, text="0 pages", font=_best_font(11, "bold"),
                                   fg=C["fg"], bg="white")
        self.count_lbl.pack(side="left")
        
        tk.Label(info_frame, text=" • ", font=_best_font(11), fg=C["fg_dim"], bg="white").pack(side="left")
        
        self.price_lbl = tk.Label(info_frame, text="₹0.00", font=_best_font(11, "bold"),
                                   fg=acc, bg="white")
        self.price_lbl.pack(side="left")
        
        tk.Frame(self, height=1, bg=C["sep"]).pack(fill="x")

        # ── Page-range strip ──────────────────────────────────────────────
        pgf = tk.Frame(self, bg=C["panel_bg"]); pgf.pack(fill="x", padx=8, pady=(4,0))
        tk.Button(pgf, text="⎘", font=FS, fg=C["fg_dim"], bg=C["btn"],
                   relief="flat", bd=0, padx=5, pady=1, cursor="hand2",
                   command=self._copy).pack(side="right", padx=(2,0))
        self.pg_text = tk.Text(pgf, height=2, font=FS, fg=C["fg_dim"],
                                bg=C["panel_bg"], relief="flat", bd=0,
                                wrap="word", cursor="xterm",
                                selectbackground=C["sel_bg"],
                                selectforeground=C["fg"],
                                state="disabled", exportselection=True)
        self.pg_text.pack(fill="x", expand=True, side="left")
        for ev in ("<MouseWheel>","<Button-4>","<Button-5>"):
            self.pg_text.bind(ev, self._mwheel)

        # ── Select-by-range ───────────────────────────────────────────────
        rbf = tk.Frame(self, bg=C["panel_bg"]); rbf.pack(fill="x", padx=8, pady=(2,4))
        tk.Label(rbf, text="Range:", font=FS, fg=C["fg_dim"],
                  bg=C["panel_bg"]).pack(side="left")
        self._range = tk.Entry(rbf, font=FS, width=18, bg="white", fg=C["fg"],
                                insertbackground=C["fg"], relief="solid", bd=1,
                                highlightthickness=0)
        self._range.pack(side="left", padx=(4,4), ipady=2)
        go = tk.Button(rbf, text="Go", font=FS, fg=C["fg_inv"], bg=acc,
                        activebackground=acc, relief="flat", bd=0, padx=8,
                        cursor="hand2", command=self._range_sel)
        go.pack(side="left")
        ToolTip(self._range, "Select pages by range  e.g.  1-5, 10, 20-25  then Go")
        self._range.bind("<Return>", lambda e: self._range_sel())

        tk.Frame(self, height=1, bg=C["sep"]).pack(fill="x")

        # ── Scrollable canvas ─────────────────────────────────────────────
        cont = tk.Frame(self, bg=C["canvas_bg"]); cont.pack(fill="both", expand=True)
        self.canvas = tk.Canvas(cont, bg=C["canvas_bg"], highlightthickness=0, bd=0)
        self.canvas.pack(side="left", fill="both", expand=True)
        vsb = ttk.Scrollbar(cont, orient="vertical", command=self.canvas.yview)
        vsb.pack(side="right", fill="y")
        self.canvas.configure(yscrollcommand=vsb.set)
        self.gf = tk.Frame(self.canvas, bg=C["canvas_bg"])
        self._win = self.canvas.create_window((0,0), window=self.gf, anchor="nw")
        self.gf.bind("<Configure>",
                      lambda e: self.canvas.configure(
                          scrollregion=self.canvas.bbox("all")))
        self.canvas.bind("<Configure>",
                          lambda e: self.canvas.itemconfig(self._win, width=e.width))
        for w in (self.canvas, self.gf, self):
            w.bind("<MouseWheel>", self._mwheel)
            w.bind("<Button-4>",   self._mwheel)
            w.bind("<Button-5>",   self._mwheel)
        
        # ── Panel drag and drop support ───────────────────────────────────
        # Allow dragging from one panel to another by clicking on the canvas background
        self._panel_drag_active = False
        self._panel_drag_start = None
        
        for w in (self.canvas, self.gf):
            w.bind("<Button-1>", self._panel_drag_start_handler)
            w.bind("<B1-Motion>", self._panel_drag_motion_handler)
            w.bind("<ButtonRelease-1>", self._panel_drag_release_handler)

        # ── Empty-state placeholder ───────────────────────────────────────
        kind = "Color" if is_col else "Black & White"
        self._empty = tk.Label(self.gf,
            text=f"No {kind} Pages\n\nOpen a PDF to get started.\nDrag thumbnails or selected pages here.",
            font=_best_font(11), fg="#aaaaaa", bg=C["canvas_bg"],
            justify="center", pady=60)

    def _mwheel(self,e):
        if e.num==4: self.canvas.yview_scroll(-1,"units")
        elif e.num==5: self.canvas.yview_scroll(1,"units")
        else: self.canvas.yview_scroll(int(-e.delta/120),"units")
        return "break"

    def populate(self, data, total=0):
        """data: [(page_num, pil, is_color, pct, rot), ...]"""
        for w in self.thumbs: w.destroy()
        self.thumbs.clear(); self.selected.clear(); self._cache.clear()
        self._total=total
        self.canvas.configure(bg=C["canvas_bg"])
        self.gf.configure(bg=C["canvas_bg"])
        if not data:
            self._empty.grid(row=0,column=0,columnspan=4,pady=60,padx=20)
        else:
            try: self._empty.grid_remove()
            except: pass

        cols=ZOOM_LEVELS[self.zoom_key][2] if self.view_mode=="grid" else 1
        for i,item in enumerate(data):
            if len(item) == 6:
                pn,pil,ic,pct,rot,ink_cov = item
            else:
                # Backwards compatibility: if ink_cov not provided
                pn,pil,ic,pct,rot = item
                ink_cov = 0
            self._cache[pn]=pil
            if self.view_mode=="list":
                card=ListRow(self.gf,pn,pil,ic,pct,rot,self._sel,self._dbl,panel=self,ink_cov=ink_cov)
                card.grid(row=i,column=0,columnspan=4,padx=THUMB_PAD,pady=3,sticky="ew")
            else:
                card=PageThumb(self.gf,pn,pil,ic,pct,rot,self._sel,self._dbl,panel=self,ink_cov=ink_cov)
                r,c=divmod(i,cols)
                card.grid(row=r,column=c,padx=THUMB_PAD,pady=THUMB_PAD,sticky="n")
            self.thumbs.append(card)
        self._info()

    def get_pil(self,pn): return self._cache.get(pn)

    def _info(self):
        n=len(self.thumbs); self.count_lbl.configure(text=f"{n} pages")
        pns=[t.page_num for t in self.thumbs]
        txt=f"Pages: {ranges_str(pns)}" if pns else "No pages"
        self.pg_text.configure(state="normal")
        self.pg_text.delete("1.0","end"); self.pg_text.insert("1.0",txt)
        self.pg_text.configure(state="disabled")
        
        # Update price
        price = self.app._calculate_panel_price(self.panel_type, n)
        self.price_lbl.configure(text=f"₹{price:.2f}")

    def _copy(self):
        pns=[t.page_num for t in self.thumbs]
        self.clipboard_clear(); self.clipboard_append(ranges_str(pns))
        self.count_lbl.configure(text="✓ Copied!",fg=C["green"])
        self.after(1500,lambda:self.count_lbl.configure(text=f"{len(self.thumbs)} pages",fg=C["fg"]))

    def _range_sel(self):
        txt=self._range.get().strip()
        if not txt: return
        maxp=self._total or (max(t.page_num for t in self.thumbs)+1 if self.thumbs else 1)
        target=parse_ranges(txt,maxp)
        self.selected={i for i,t in enumerate(self.thumbs) if t.page_num in target}
        self._refresh(); self.app.on_sel_change(self.panel_type)
        self._range.delete(0,"end")
        self.app._status(f"Range: {len(self.selected)} page(s) selected in {self.panel_type.upper()}")

    def _sel(self,thumb,ctrl,shift):
        idx=self.thumbs.index(thumb)
        if shift and self._last is not None:
            lo,hi=sorted([self._last,idx]); ns=set(range(lo,hi+1))
            self.selected=(self.selected|ns) if ctrl else ns
        elif ctrl: self.selected^={idx}
        else: self.selected={idx}
        self._last=idx; self._refresh(); self.app.on_sel_change(self.panel_type)

    def _dbl(self,thumb): self.app.preview_page(thumb.page_num)

    def _refresh(self):
        for i,t in enumerate(self.thumbs): t.set_selected(i in self.selected)

    def get_sel_pages(self): return [self.thumbs[i].page_num for i in sorted(self.selected)]
    def get_all_pages(self): return [t.page_num for t in self.thumbs]

    def select_all(self):
        self.selected=set(range(len(self.thumbs))); self._refresh(); self.app.on_sel_change(self.panel_type)

    def deselect_all(self):
        self.selected.clear(); self._refresh(); self.app.on_sel_change(self.panel_type)

    def set_zoom(self,k): self.zoom_key=k
    def set_view(self,m): self.view_mode=m
    
    # ── Panel-level drag and drop methods ─────────────────────────────────
    def _panel_drag_start_handler(self, e):
        """Start drag from panel background - only if there are selected pages"""
        if not self.selected or not self.thumbs:
            return
        # Check if click was on canvas background (not on a thumbnail)
        widget = e.widget.winfo_containing(e.x_root, e.y_root)
        # If clicked directly on canvas or gf (not on a thumbnail widget)
        if widget in (self.canvas, self.gf):
            self._panel_drag_start = (e.x_root, e.y_root)
            self._panel_drag_active = False
    
    def _panel_drag_motion_handler(self, e):
        """Handle drag motion from panel background"""
        if self._panel_drag_start is None:
            return
        
        start_x, start_y = self._panel_drag_start
        # Check if drag distance is sufficient
        if not self._panel_drag_active and (abs(e.x_root - start_x) > 8 or abs(e.y_root - start_y) > 8):
            self._panel_drag_active = True
            self._begin_panel_drag(e)
        
        if self._panel_drag_active and hasattr(self, '_panel_ghost'):
            # Move ghost
            try:
                self._panel_ghost.geometry(f"+{e.x_root + 18}+{e.y_root + 10}")
            except:
                pass
            
            # Highlight target panel
            other_panel = self.app.bw_panel if self.panel_type == "color" else self.app.color_panel
            try:
                in_target = (other_panel.winfo_rootx() <= e.x_root <= other_panel.winfo_rootx() + other_panel.winfo_width() and
                            other_panel.winfo_rooty() <= e.y_root <= other_panel.winfo_rooty() + other_panel.winfo_height())
                if in_target:
                    other_panel.configure(bg=C["drop_glow"], highlightbackground=C["sel_bdr"], highlightthickness=3)
                    other_panel.canvas.configure(bg=C["drop_glow"])
                else:
                    other_panel.configure(bg=C["panel_bg"], highlightbackground=C["panel_border"], highlightthickness=1)
                    other_panel.canvas.configure(bg=C["canvas_bg"])
            except:
                pass
    
    def _panel_drag_release_handler(self, e):
        """Handle drag release from panel background"""
        if not self._panel_drag_active:
            self._panel_drag_start = None
            return
        
        # Destroy ghost
        if hasattr(self, '_panel_ghost'):
            try:
                self._panel_ghost.destroy()
            except:
                pass
            delattr(self, '_panel_ghost')
        
        # Reset target panel highlight
        other_panel = self.app.bw_panel if self.panel_type == "color" else self.app.color_panel
        try:
            other_panel.configure(bg=C["panel_bg"], highlightbackground=C["panel_border"], highlightthickness=1)
            other_panel.canvas.configure(bg=C["canvas_bg"])
        except:
            pass
        
        # Check if dropped on target panel
        try:
            in_target = (other_panel.winfo_rootx() <= e.x_root <= other_panel.winfo_rootx() + other_panel.winfo_width() and
                        other_panel.winfo_rooty() <= e.y_root <= other_panel.winfo_rooty() + other_panel.winfo_height())
            if in_target:
                # Get selected pages and move them
                pages = self.get_sel_pages()
                if pages:
                    direction = "color_to_bw" if self.panel_type == "color" else "bw_to_color"
                    self.app.move_pages(pages, direction)
        except:
            pass
        
        self._panel_drag_active = False
        self._panel_drag_start = None
    
    def _begin_panel_drag(self, e):
        """Create ghost window for panel drag"""
        sel_pages = self.get_sel_pages()
        if not sel_pages:
            return
        
        n = len(sel_pages)
        icon = "🎨" if self.panel_type == "color" else "◑"
        g = tk.Toplevel(self)
        g.overrideredirect(True)
        g.configure(bg=C["sel_bg"])
        g.attributes("-alpha", 0.88)
        tk.Label(g, text=f"  {icon}  {n} page{'s' if n > 1 else ''}  ",
                font=FBT, fg=C["fg"], bg=C["sel_bg"], padx=10, pady=8).pack()
        g.geometry(f"+{e.x_root + 18}+{e.y_root + 10}")
        self._panel_ghost = g
    
    def get_selected_page_nums(self):
        """Get list of selected page numbers"""
        return [self.thumbs[i].page_num for i in sorted(self.selected)]


# ══════════════════════════════════════════════════════════════════════════════
#  BINDING SETTINGS DIALOG
# ══════════════════════════════════════════════════════════════════════════════

class BindingSettingsDialog(tk.Toplevel):
    def __init__(self, parent, app):
        super().__init__(parent)
        self.app = app
        self.title("Binding Settings")
        self.configure(bg=C["panel_bg"])
        self.resizable(False, False)
        self.grab_set()
        self.transient(parent)
        
        # Make a deep copy of binding_types to avoid modifying the original
        self.binding_types = copy.deepcopy(app.settings.get("binding_types", {}))
        self._build()
        
        # Center on parent
        self.update_idletasks()
        x = parent.winfo_x() + (parent.winfo_width() - self.winfo_width()) // 2
        y = parent.winfo_y() + (parent.winfo_height() - self.winfo_height()) // 2
        self.geometry(f"+{x}+{y}")
    
    def _build(self):
        # Header
        hdr = tk.Frame(self, bg=C["hdr_bg"], height=48)
        hdr.pack(fill="x")
        hdr.pack_propagate(False)
        tk.Label(hdr, text="📚 BINDING PRICES", font=FBG, fg=C["fg"], bg=C["hdr_bg"]).pack(side="left", padx=16, pady=12)
        
        # Body
        body = tk.Frame(self, bg=C["panel_bg"])
        body.pack(fill="both", expand=True, padx=16, pady=12)
        
        # Instructions
        tk.Label(body, text="Edit binding costs for different page ranges (in ₹):", 
                font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).pack(anchor="w", pady=(0, 12))
        
        # Create frames for each binding type
        self.binding_entries = {}
        page_ranges = ["1-50", "51-100", "101-150", "151-200", "201-250"]
        
        # Header row
        header_frame = tk.Frame(body, bg=C["panel_bg"])
        header_frame.pack(fill="x", pady=(0, 8))
        tk.Label(header_frame, text="Binding Type", font=FB, fg=C["fg"], bg=C["panel_bg"], width=20, anchor="w").pack(side="left", padx=4)
        for rng in page_ranges:
            tk.Label(header_frame, text=rng, font=FB, fg=C["fg"], bg=C["panel_bg"], width=12, anchor="center").pack(side="left", padx=2)
        
        # Data rows
        for binding_type, prices in self.binding_types.items():
            row_frame = tk.Frame(body, bg=C["panel_bg"])
            row_frame.pack(fill="x", pady=4)
            
            tk.Label(row_frame, text=binding_type, font=FB, fg=C["fg"], bg=C["panel_bg"], width=20, anchor="w").pack(side="left", padx=4)
            
            self.binding_entries[binding_type] = {}
            for rng in page_ranges:
                price_var = tk.DoubleVar(value=prices.get(rng, 0))
                self.binding_entries[binding_type][rng] = price_var
                entry = tk.Spinbox(row_frame, from_=0, to=10000, increment=5, width=10, textvariable=price_var,
                                  font=FB, bg=C["btn"], fg=C["fg"], buttonbackground=C["btn"])
                entry.pack(side="left", padx=2)
        
        # Buttons
        btn_frame = tk.Frame(self, bg=C["panel_bg"])
        btn_frame.pack(fill="x", padx=16, pady=12)
        
        tk.Button(btn_frame, text="Save", command=self._save_and_close,
                 font=FBT, fg=C["fg_inv"], bg=C["bw_acc"], relief="flat", padx=24, pady=8).pack(side="right", padx=4)
        tk.Button(btn_frame, text="Cancel", command=self.destroy,
                 font=FBT, fg=C["fg"], bg=C["btn"], relief="flat", padx=24, pady=8).pack(side="right")
    
    def _save_and_close(self):
        """Save binding settings"""
        page_ranges = ["1-50", "51-100", "101-150", "151-200", "201-250"]
        
        # Collect all the edited values from spinboxes
        for binding_type in self.binding_types:
            for rng in page_ranges:
                if binding_type in self.binding_entries and rng in self.binding_entries[binding_type]:
                    # Get the value from the spinbox variable
                    new_val = self.binding_entries[binding_type][rng].get()
                    self.binding_types[binding_type][rng] = new_val
        
        # Update app settings with new binding types
        self.app.settings["binding_types"] = self.binding_types
        
        # Load fresh config from file
        cfg = load_cfg()
        # Update settings in config (this preserves other settings like recent files, sat, px, etc.)
        cfg["settings"] = self.app.settings
        
        # Save to config file
        success = save_cfg(cfg)
        
        if success:
            # Verify the save worked by reloading from file
            cfg_verify = load_cfg()
            saved_binding_types = cfg_verify.get("settings", {}).get("binding_types", {})
            
            # Show confirmation
            messagebox.showinfo("Success", 
                f"✓ Binding prices saved successfully!\n\n"
                f"Location: {CONFIG_FILE}")
        else:
            messagebox.showerror("Save Failed", 
                f"✗ Failed to save binding settings!\n\n"
                f"Location: {CONFIG_FILE}\n\n"
                f"Check file permissions.\n"
                f"Changes will be lost when you close the app.")
        
        self.destroy()


# ══════════════════════════════════════════════════════════════════════════════
#  PRINT DIALOG
# ══════════════════════════════════════════════════════════════════════════════

class PrintDialog(tk.Toplevel):
    def __init__(self,parent,app,mode="both"):
        super().__init__(parent); self.app=app; self.mode=mode; self.result=None
        self.title("Print Options"); self.configure(bg=C["panel_bg"])
        self.resizable(False,False); self.grab_set(); self._build(); self.transient(parent)
        self.update_idletasks()
        x=parent.winfo_x()+(parent.winfo_width()-self.winfo_width())//2
        y=parent.winfo_y()+(parent.winfo_height()-self.winfo_height())//2
        self.geometry(f"+{x}+{y}")

    def _L(self,p,t,**kw): return tk.Label(p,text=t,font=FB,fg=C["fg"],bg=C["panel_bg"],**kw)

    def _sec(self,p,t):
        f=tk.Frame(p,bg=C["panel_bg"]); f.pack(fill="x",pady=(8,0))
        tk.Label(f,text=t,font=FH,fg=C["bw_acc"],bg=C["panel_bg"]).pack(anchor="w",padx=10,pady=(8,2))
        tk.Frame(f,height=1,bg=C["sep"]).pack(fill="x",padx=10)
        inn=tk.Frame(f,bg=C["panel_bg"]); inn.pack(fill="x",padx=10,pady=6); return inn

    def _build(self):
        tb=tk.Frame(self,bg=C["hdr_bg"],height=48); tb.pack(fill="x"); tb.pack_propagate(False)
        tk.Label(tb,text="🖨  PRINT SETTINGS",font=FBG,fg=C["fg"],bg=C["hdr_bg"]).pack(side="left",padx=16,pady=12)
        body=tk.Frame(self,bg=C["panel_bg"]); body.pack(fill="both",expand=True,padx=2,pady=2)
        prn=get_printers()
        # Mode
        s1=self._sec(body,"WHAT TO PRINT"); self.mode_var=tk.StringVar(value=self.mode)
        for t,v in [("Both (one click)","both"),("Color only","color"),("B/W only","bw")]:
            tk.Radiobutton(s1,text=t,variable=self.mode_var,value=v,font=FB,fg=C["fg"],bg=C["panel_bg"],
                            selectcolor=C["btn"],activebackground=C["panel_bg"],activeforeground=C["fg"]).pack(anchor="w",pady=1)
        # Printers
        for title,attr in [("COLOR PRINTER","_cpv"),("B/W PRINTER","_bpv")]:
            s=self._sec(body,title); v=tk.StringVar(value=prn[0]); setattr(self,attr,v)
            self._L(s,"Printer:").grid(row=0,column=0,sticky="w",pady=2)
            ttk.Combobox(s,textvariable=v,values=prn,width=32,font=FB).grid(row=0,column=1,padx=8,sticky="w")
        # Paper
        sp=self._sec(body,"PAPER & ORIENTATION")
        default_paper = self.app.settings.get("default_paper", "A4 (210×297mm)")
        default_orient = self.app.settings.get("default_orientation", "Portrait")
        self.pv=tk.StringVar(value=default_paper); self.ov=tk.StringVar(value=default_orient)
        self._L(sp,"Size:").grid(row=0,column=0,sticky="w")
        cb=ttk.Combobox(sp,textvariable=self.pv,values=list(PAPER_SIZES.keys()),width=26,font=FB)
        cb.grid(row=0,column=1,padx=8,sticky="w"); cb.bind("<<ComboboxSelected>>",self._pchg)
        self._L(sp,"Orient:").grid(row=1,column=0,sticky="w",pady=4)
        ttk.Combobox(sp,textvariable=self.ov,values=["Portrait","Landscape","Auto"],
                      width=14,font=FB).grid(row=1,column=1,padx=8,sticky="w")
        self._cf=tk.Frame(sp,bg=C["panel_bg"]); self._cf.grid(row=2,column=0,columnspan=2,sticky="w")
        self._L(self._cf,"W(in):").pack(side="left")
        self.cw=tk.Entry(self._cf,width=6,font=FB,bg=C["btn"],fg=C["fg"],insertbackground="white"); self.cw.pack(side="left",padx=4)
        self._L(self._cf,"H(in):").pack(side="left")
        self.ch=tk.Entry(self._cf,width=6,font=FB,bg=C["btn"],fg=C["fg"],insertbackground="white"); self.ch.pack(side="left",padx=4)
        self._cf.grid_remove()
        # Binding (add to same section as paper)
        binding_types = list(self.app.settings.get("binding_types", {}).keys())
        default_binding = self.app.settings.get("default_binding", "None")
        self.bv=tk.StringVar(value=default_binding)
        self._L(sp,"Binding:").grid(row=3,column=0,sticky="w",pady=4)
        bcb=ttk.Combobox(sp,textvariable=self.bv,values=binding_types,width=24,font=FB)
        bcb.grid(row=3,column=1,padx=8,sticky="w")
        bcb.bind("<<ComboboxSelected>>", lambda e: self._update_binding_cost())
        # Binding cost label (updated based on total pages)
        self.binding_cost_label=self._L(sp,"Cost: ₹0")
        self.binding_cost_label.grid(row=3,column=2,padx=8,sticky="w")
        # Binding settings button
        tk.Button(sp,text="⚙ Edit",font=FT,fg=C["fg"],bg=C["btn"],
                  relief="flat",bd=0,padx=4,pady=2,cursor="hand2",
                  command=self._edit_binding).grid(row=4,column=1,sticky="w",pady=4)
        # Initial cost display
        self._update_binding_cost()
        # Scale
        default_scale = self.app.settings.get("default_scale", "Fit to Page")
        ss=self._sec(body,"SCALING"); self.sv=tk.StringVar(value=default_scale)
        for t in ["Fit to Page","Actual Size (100%)","Shrink to Fit","Fill Page (Crop)","Custom %..."]:
            tk.Radiobutton(ss,text=t,variable=self.sv,value=t,font=FB,fg=C["fg"],bg=C["panel_bg"],
                            selectcolor=C["btn"],activebackground=C["panel_bg"],activeforeground=C["fg"],
                            command=self._schg).pack(anchor="w",pady=1)
        self._zr=tk.Frame(ss,bg=C["panel_bg"]); self._zr.pack(anchor="w")
        self._L(self._zr,"Zoom %:").pack(side="left")
        self.ze=tk.Entry(self._zr,width=6,font=FB,bg=C["btn"],fg=C["fg"],insertbackground="white")
        self.ze.insert(0,"100"); self.ze.pack(side="left",padx=4); self._zr.pack_forget()
        # Options
        default_grayscale = self.app.settings.get("grayscale_bw", True)
        so=self._sec(body,"OPTIONS")
        self.cpv=tk.IntVar(value=1); self.gv=tk.BooleanVar(value=default_grayscale)
        self.dv=tk.StringVar(value="Single-sided"); self.collv=tk.BooleanVar(value=True)
        r1=tk.Frame(so,bg=C["panel_bg"]); r1.pack(fill="x",pady=2)
        self._L(r1,"Copies:").pack(side="left")
        tk.Spinbox(r1,from_=1,to=999,width=5,textvariable=self.cpv,font=FB,bg=C["btn"],fg=C["fg"],
                    buttonbackground=C["btn"],insertbackground="white").pack(side="left",padx=6)
        r2=tk.Frame(so,bg=C["panel_bg"]); r2.pack(fill="x",pady=2)
        self._L(r2,"Duplex:").pack(side="left")
        ttk.Combobox(r2,textvariable=self.dv,values=["Single-sided","Long-edge flip","Short-edge flip"],
                      width=18,font=FB).pack(side="left",padx=6)
        for var,txt in [(self.gv,"Force grayscale on B/W printer"),(self.collv,"Collate copies")]:
            tk.Checkbutton(so,text=txt,variable=var,font=FB,fg=C["fg"],bg=C["panel_bg"],
                            selectcolor=C["btn"],activebackground=C["panel_bg"],
                            activeforeground=C["fg"]).pack(anchor="w",pady=1)
        # Buttons
        br=tk.Frame(self,bg=C["panel_bg"]); br.pack(fill="x",padx=12,pady=10)
        tk.Button(br,text="✕ Cancel",command=self.destroy,font=FBT,fg=C["fg"],bg=C["btn"],relief="flat",padx=12,pady=7).pack(side="right",padx=4)
        tk.Button(br,text="🖨 PRINT NOW",command=self._ok,font=FBT,fg=C["fg"],bg=C["col_acc"],relief="flat",padx=12,pady=7).pack(side="right",padx=4)

    def _pchg(self,e=None):
        if self.pv.get()=="Custom...": self._cf.grid()
        else: self._cf.grid_remove()
    def _schg(self):
        if self.sv.get()=="Custom %...": self._zr.pack(anchor="w")
        else: self._zr.pack_forget()
    def _edit_binding(self):
        """Open binding settings editor"""
        BindingSettingsDialog(self, self.app)
    def _update_binding_cost(self):
        """Update the binding cost label based on selected binding type and total pages"""
        binding_type = self.bv.get()
        total_pages = len(self.app.color_pages) + len(self.app.bw_pages)
        binding_cost = calculate_binding_cost(total_pages, binding_type, self.app.settings)
        self.binding_cost_label.configure(text=f"Cost: ₹{binding_cost}")
    def _ok(self):
        self.result={"mode":self.mode_var.get(),"color_printer":self._cpv.get(),
                     "bw_printer":self._bpv.get(),"paper":self.pv.get(),
                     "orientation":self.ov.get(),"custom_w":self.cw.get(),
                     "custom_h":self.ch.get(),"scale":self.sv.get(),
                     "zoom_pct":self.ze.get(),"copies":self.cpv.get(),
                     "grayscale_bw":self.gv.get(),"duplex":self.dv.get(),
                     "collate":self.collv.get(),"binding_type":self.bv.get()}
        self.destroy()


# ══════════════════════════════════════════════════════════════════════════════
#  PAGE PREVIEW
# ══════════════════════════════════════════════════════════════════════════════

class PagePreview(tk.Toplevel):
    def __init__(self,parent,doc,pn,rots=None,app=None):
        super().__init__(parent); self.doc=doc; self.pn=pn; self.rots=rots or {}; self.zoom=-1
        self.app=app  # Store app reference for settings
        self.title(f"Page {pn+1} Preview"); self.configure(bg=C["panel_bg"]); self.geometry("760x880")
        self._build()
        # Force window to update and get real dimensions before rendering
        self.update_idletasks()
        self.after(10, self._render)  # Delay render slightly so canvas has real dimensions

    def _build(self):
        tb=tk.Frame(self,bg=C["hdr_bg"],height=44); tb.pack(fill="x"); tb.pack_propagate(False)
        self.plbl=tk.Label(tb,text=f"Page {self.pn+1}",font=FH,fg=C["fg"],bg=C["hdr_bg"])
        self.plbl.pack(side="left",padx=12,pady=10)
        for t,v in [("50%",.5),("75%",.75),("100%",1.),("125%",1.25),("150%",1.5),("200%",2.),("Fit",-1)]:
            tk.Button(tb,text=t,font=FS,bg=C["btn"],fg=C["fg"],relief="flat",bd=0,padx=8,pady=4,
                       cursor="hand2",command=lambda v=v:self._sz(v)).pack(side="left",padx=2,pady=6)
        nav=tk.Frame(self,bg=C["panel_bg"]); nav.pack(fill="x",pady=2)
        tk.Button(nav,text="◀ Prev",font=FBT,bg=C["btn"],fg=C["fg"],relief="flat",padx=8,pady=4,
                   cursor="hand2",command=lambda:self._nav(-1)).pack(side="left",padx=8)
        tk.Button(nav,text="Next ▶",font=FBT,bg=C["btn"],fg=C["fg"],relief="flat",padx=8,pady=4,
                   cursor="hand2",command=lambda:self._nav(1)).pack(side="left")
        c=tk.Frame(self,bg=C["panel_bg"]); c.pack(fill="both",expand=True)
        self.cv=tk.Canvas(c,bg="#252535",highlightthickness=0); self.cv.pack(side="left",fill="both",expand=True)
        vsb=ttk.Scrollbar(c,orient="vertical",command=self.cv.yview); vsb.pack(side="right",fill="y")
        hsb=ttk.Scrollbar(self,orient="horizontal",command=self.cv.xview); hsb.pack(fill="x")
        self.cv.configure(yscrollcommand=vsb.set,xscrollcommand=hsb.set)
        self.cv.bind("<MouseWheel>",lambda e:self.cv.yview_scroll(int(-e.delta/120),"units"))

    def _sz(self,v): self.zoom=v; self._render()
    def _nav(self,d):
        self.pn=max(0,min(len(self.doc)-1,self.pn+d)); self.plbl.configure(text=f"Page {self.pn+1}"); self._render()
    def _render(self):
        page=self.doc[self.pn]
        # Get preview quality from settings
        quality_multiplier = 1.5
        if self.app and hasattr(self.app, 'settings'):
            quality_multiplier = self.app.settings.get("preview_quality", 1.5)
        
        if self.zoom==-1:
            cw=self.cv.winfo_width(); ch=self.cv.winfo_height()
            # Use default size if canvas not ready yet
            if cw <= 1: cw = 700
            if ch <= 1: ch = 820
            sc=min(cw/page.rect.width,ch/page.rect.height)*.95
        else: sc=self.zoom*quality_multiplier
        pix=page.get_pixmap(matrix=fitz.Matrix(sc,sc),alpha=False)
        img=Image.frombytes("RGB",[pix.width,pix.height],pix.samples)
        rot=self.rots.get(self.pn,0)
        if rot: img=img.rotate(-rot,expand=True)
        self._photo=ImageTk.PhotoImage(img)
        self.cv.delete("all"); self.cv.create_image(4,4,anchor="nw",image=self._photo)
        self.cv.configure(scrollregion=(0,0,img.width+8,img.height+8))


# ══════════════════════════════════════════════════════════════════════════════
#  SETTINGS DIALOG
# ══════════════════════════════════════════════════════════════════════════════

# ══════════════════════════════════════════════════════════════════════════════
#  PRICE MODES DIALOG
# ══════════════════════════════════════════════════════════════════════════════

class PriceModesDialog(tk.Toplevel):
    def __init__(self, parent, app):
        super().__init__(parent)
        self.app = app
        self.title("Manage Price Modes")
        self.configure(bg=C["panel_bg"])
        self.resizable(False, False)
        self.grab_set()
        self.transient(parent)
        
        self.price_modes = dict(app.settings.get("price_modes", {}))
        self._build()
        
        # Center on parent
        self.update_idletasks()
        x = parent.winfo_x() + (parent.winfo_width() - self.winfo_width()) // 2
        y = parent.winfo_y() + (parent.winfo_height() - self.winfo_height()) // 2
        self.geometry(f"+{x}+{y}")
    
    def _build(self):
        # Header
        hdr = tk.Frame(self, bg=C["hdr_bg"], height=48)
        hdr.pack(fill="x")
        hdr.pack_propagate(False)
        tk.Label(hdr, text="💰 MANAGE PRICE MODES", font=FBG, fg=C["fg"], bg=C["hdr_bg"]).pack(side="left", padx=16, pady=12)
        
        # Body
        body = tk.Frame(self, bg=C["panel_bg"])
        body.pack(fill="both", expand=True, padx=16, pady=12)
        
        # Instructions
        tk.Label(body, text="Create and manage different pricing modes for various paper types:", 
                font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).pack(anchor="w", pady=(0, 8))
        
        # Listbox with modes
        list_frame = tk.Frame(body, bg=C["panel_bg"])
        list_frame.pack(fill="both", expand=True, pady=(0, 8))
        
        scrollbar = tk.Scrollbar(list_frame)
        scrollbar.pack(side="right", fill="y")
        
        self.mode_listbox = tk.Listbox(list_frame, font=FB, bg="white", fg=C["fg"],
                                       selectbackground=C["sel_bg"], selectforeground=C["fg"],
                                       height=8, yscrollcommand=scrollbar.set)
        self.mode_listbox.pack(side="left", fill="both", expand=True)
        scrollbar.config(command=self.mode_listbox.yview)
        
        self._refresh_list()
        
        # Buttons
        btn_frame = tk.Frame(body, bg=C["panel_bg"])
        btn_frame.pack(fill="x", pady=(8, 0))
        
        tk.Button(btn_frame, text="➕ Add New Mode", command=self._add_mode,
                 font=FB, fg=C["fg_inv"], bg=C["col_acc"], relief="flat", padx=12, pady=6).pack(side="left", padx=(0, 4))
        
        tk.Button(btn_frame, text="✏ Edit Selected", command=self._edit_mode,
                 font=FB, fg=C["fg"], bg=C["btn"], relief="flat", padx=12, pady=6).pack(side="left", padx=2)
        
        tk.Button(btn_frame, text="🗑 Delete Selected", command=self._delete_mode,
                 font=FB, fg=C["fg"], bg=C["btn"], relief="flat", padx=12, pady=6).pack(side="left", padx=2)
        
        # Close button
        tk.Frame(self, height=1, bg=C["sep"]).pack(fill="x")
        close_frame = tk.Frame(self, bg=C["panel_bg"])
        close_frame.pack(fill="x", padx=16, pady=12)
        
        tk.Button(close_frame, text="Close", command=self._save_and_close,
                 font=FBT, fg=C["fg_inv"], bg=C["bw_acc"], relief="flat", padx=24, pady=8).pack(side="right")
    
    def _refresh_list(self):
        self.mode_listbox.delete(0, tk.END)
        for mode_name, prices in self.price_modes.items():
            display = f"{mode_name}  —  Color: ₹{prices['color_price']:.2f}  |  B/W: ₹{prices['bw_price_first_10']:.2f} / ₹{prices['bw_price_after_10']:.2f}"
            self.mode_listbox.insert(tk.END, display)
    
    def _add_mode(self):
        dialog = EditPriceModeDialog(self, None, None)
        self.wait_window(dialog)
        if dialog.result:
            name, prices = dialog.result
            if name in self.price_modes:
                messagebox.showwarning("Duplicate Name", f"A mode named '{name}' already exists.", parent=self)
            else:
                self.price_modes[name] = prices
                self._refresh_list()
    
    def _edit_mode(self):
        selection = self.mode_listbox.curselection()
        if not selection:
            messagebox.showinfo("No Selection", "Please select a mode to edit.", parent=self)
            return
        
        mode_name = list(self.price_modes.keys())[selection[0]]
        old_prices = self.price_modes[mode_name]
        
        dialog = EditPriceModeDialog(self, mode_name, old_prices)
        self.wait_window(dialog)
        if dialog.result:
            new_name, new_prices = dialog.result
            if new_name != mode_name and new_name in self.price_modes:
                messagebox.showwarning("Duplicate Name", f"A mode named '{new_name}' already exists.", parent=self)
            else:
                # Remove old and add new
                del self.price_modes[mode_name]
                self.price_modes[new_name] = new_prices
                self._refresh_list()
    
    def _delete_mode(self):
        selection = self.mode_listbox.curselection()
        if not selection:
            messagebox.showinfo("No Selection", "Please select a mode to delete.", parent=self)
            return
        
        mode_name = list(self.price_modes.keys())[selection[0]]
        
        # Prevent deleting if it's the only mode
        if len(self.price_modes) == 1:
            messagebox.showwarning("Cannot Delete", "You must have at least one price mode.", parent=self)
            return
        
        if messagebox.askyesno("Confirm Delete", f"Delete '{mode_name}'?", parent=self):
            del self.price_modes[mode_name]
            self._refresh_list()
    
    def _save_and_close(self):
        # Save to app settings
        self.app.settings["price_modes"] = self.price_modes
        
        # Make sure active mode still exists
        active = self.app.settings.get("active_price_mode")
        if active not in self.price_modes:
            # Switch to first available mode
            self.app.settings["active_price_mode"] = list(self.price_modes.keys())[0]
            first_mode = self.price_modes[self.app.settings["active_price_mode"]]
            self.app.settings["color_price"] = first_mode["color_price"]
            self.app.settings["bw_price_first_10"] = first_mode["bw_price_first_10"]
            self.app.settings["bw_price_after_10"] = first_mode["bw_price_after_10"]
        
        # Save config
        cfg = load_cfg()
        cfg["settings"] = self.app.settings
        if not save_cfg(cfg):
            messagebox.showerror("Save Error", 
                "Failed to save price modes!\n\n"
                f"Config file: {CONFIG_FILE}\n\n"
                "Check that you have write permissions to this location.\n"
                "Your changes will be lost when you close the app.",
                parent=self)
        
        # Refresh UI
        self.app._refresh_price_mode_selector()
        self.app._update_prices()
        
        self.destroy()


class EditPriceModeDialog(tk.Toplevel):
    def __init__(self, parent, mode_name, prices):
        super().__init__(parent)
        self.result = None
        self.title("Edit Price Mode" if mode_name else "Add Price Mode")
        self.configure(bg=C["panel_bg"])
        self.resizable(False, False)
        self.grab_set()
        self.transient(parent)
        
        self._build(mode_name, prices)
        
        # Center on parent
        self.update_idletasks()
        x = parent.winfo_x() + (parent.winfo_width() - self.winfo_width()) // 2
        y = parent.winfo_y() + (parent.winfo_height() - self.winfo_height()) // 2
        self.geometry(f"+{x}+{y}")
    
    def _build(self, mode_name, prices):
        # Header
        hdr = tk.Frame(self, bg=C["hdr_bg"], height=44)
        hdr.pack(fill="x")
        hdr.pack_propagate(False)
        title = "Edit Price Mode" if mode_name else "Add New Price Mode"
        tk.Label(hdr, text=title, font=FH, fg=C["fg"], bg=C["hdr_bg"]).pack(side="left", padx=16, pady=10)
        
        # Body
        body = tk.Frame(self, bg=C["panel_bg"])
        body.pack(fill="both", expand=True, padx=16, pady=12)
        
        # Mode name
        tk.Label(body, text="Mode Name:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=0, column=0, sticky="w", pady=4)
        self.name_var = tk.StringVar(value=mode_name or "")
        tk.Entry(body, textvariable=self.name_var, font=FB, width=25, bg="white", fg=C["fg"]).grid(row=0, column=1, sticky="w", padx=8, pady=4)
        
        # Color price
        tk.Label(body, text="Color Price (₹):", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=1, column=0, sticky="w", pady=4)
        self.color_var = tk.DoubleVar(value=prices["color_price"] if prices else 15.0)
        tk.Spinbox(body, from_=0, to=1000, increment=0.5, width=10, textvariable=self.color_var,
                   font=FB, bg="white", fg=C["fg"]).grid(row=1, column=1, sticky="w", padx=8, pady=4)
        
        # B/W first 10
        tk.Label(body, text="B/W First 10 (₹):", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=2, column=0, sticky="w", pady=4)
        self.bw_first_var = tk.DoubleVar(value=prices["bw_price_first_10"] if prices else 3.0)
        tk.Spinbox(body, from_=0, to=1000, increment=0.5, width=10, textvariable=self.bw_first_var,
                   font=FB, bg="white", fg=C["fg"]).grid(row=2, column=1, sticky="w", padx=8, pady=4)
        
        # B/W after 10
        tk.Label(body, text="B/W After 10 (₹):", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=3, column=0, sticky="w", pady=4)
        self.bw_after_var = tk.DoubleVar(value=prices["bw_price_after_10"] if prices else 2.0)
        tk.Spinbox(body, from_=0, to=1000, increment=0.5, width=10, textvariable=self.bw_after_var,
                   font=FB, bg="white", fg=C["fg"]).grid(row=3, column=1, sticky="w", padx=8, pady=4)
        
        # Buttons
        btn_frame = tk.Frame(self, bg=C["panel_bg"])
        btn_frame.pack(fill="x", padx=16, pady=(0, 12))
        
        tk.Button(btn_frame, text="Cancel", command=self.destroy,
                 font=FB, fg=C["fg"], bg=C["btn"], relief="flat", padx=12, pady=6).pack(side="right", padx=4)
        
        tk.Button(btn_frame, text="Save", command=self._save,
                 font=FBT, fg=C["fg_inv"], bg=C["col_acc"], relief="flat", padx=12, pady=6).pack(side="right")
    
    def _save(self):
        name = self.name_var.get().strip()
        if not name:
            messagebox.showwarning("Invalid Name", "Please enter a mode name.", parent=self)
            return
        
        self.result = (name, {
            "color_price": self.color_var.get(),
            "bw_price_first_10": self.bw_first_var.get(),
            "bw_price_after_10": self.bw_after_var.get(),
        })
        self.destroy()


# ══════════════════════════════════════════════════════════════════════════════
#  BILL BREAKDOWN DIALOG
# ══════════════════════════════════════════════════════════════════════════════

class BillDialog(tk.Toplevel):
    def __init__(self, parent, workspace):
        super().__init__(parent)
        self.workspace = workspace
        self.title("Detailed Bill Breakdown")
        self.configure(bg=C["panel_bg"])
        self.resizable(False, False)
        self.grab_set()
        self.transient(parent)
        
        self._build()
        
        # Center on parent
        self.update_idletasks()
        x = parent.winfo_rootx() + (parent.winfo_width() - self.winfo_width()) // 2
        y = parent.winfo_rooty() + (parent.winfo_height() - self.winfo_height()) // 2
        self.geometry(f"+{x}+{y}")
    
    def _build(self):
        # Header
        hdr = tk.Frame(self, bg=C["hdr_bg"], height=48)
        hdr.pack(fill="x")
        hdr.pack_propagate(False)
        tk.Label(hdr, text="🧾 DETAILED BILL BREAKDOWN", font=FBG, fg=C["fg_inv"], bg=C["hdr_bg"]).pack(side="left", padx=16, pady=12)
        
        # Body
        body = tk.Frame(self, bg=C["panel_bg"])
        body.pack(fill="both", expand=True, padx=20, pady=15)
        
        # Doc name and Price mode info
        doc_name = os.path.basename(self.workspace.pdf_path) if self.workspace.pdf_path else "No PDF Loaded"
        mode_name = self.workspace._price_mode_var.get()
        
        info_frame = tk.Frame(body, bg=C["panel_bg"])
        info_frame.pack(fill="x", pady=(0, 15))
        
        tk.Label(info_frame, text="File Name:", font=FBT, fg=C["fg"], bg=C["panel_bg"]).grid(row=0, column=0, sticky="w")
        tk.Label(info_frame, text=doc_name, font=FB, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=0, column=1, sticky="w", padx=10)
        
        tk.Label(info_frame, text="Paper Type:", font=FBT, fg=C["fg"], bg=C["panel_bg"]).grid(row=1, column=0, sticky="w", pady=(4,0))
        tk.Label(info_frame, text=mode_name, font=FB, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=1, column=1, sticky="w", padx=10, pady=(4,0))

        # Receipt box frame (to look like a paper bill)
        receipt = tk.Frame(body, bg="white", relief="solid", bd=1, padx=15, pady=15)
        receipt.pack(fill="both", expand=True)
        
        # Column headers
        grid_frame = tk.Frame(receipt, bg="white")
        grid_frame.pack(fill="x")
        
        headers = [("Item Description", 22, "w"), ("Qty/Pages", 10, "center"), ("Rate (₹)", 12, "e"), ("Amount (₹)", 14, "e")]
        for col_idx, (text, w, anchor) in enumerate(headers):
            lbl = tk.Label(grid_frame, text=text, font=FBT, fg=C["fg"], bg="white", width=w, anchor=anchor)
            lbl.grid(row=0, column=col_idx, sticky="nsew", pady=4)
        
        # Line below headers
        tk.Frame(receipt, height=1, bg=C["sep"]).pack(fill="x", pady=6)
        
        # Calculations
        num_color = len(self.workspace.color_pages)
        color_rate = self.workspace.settings.get("color_price", 15.0)
        color_cost = self.workspace._calculate_panel_price("color", num_color)
        color_range = ranges_str(self.workspace.color_pages)
        
        num_bw = len(self.workspace.bw_pages)
        bw_rate_t1 = self.workspace.settings.get("bw_price_first_10", 3.0)
        bw_rate_t2 = self.workspace.settings.get("bw_price_after_10", 2.0)
        
        num_bw_t1 = min(10, num_bw)
        num_bw_t2 = max(0, num_bw - 10)
        
        bw_cost_t1 = num_bw_t1 * bw_rate_t1
        bw_cost_t2 = num_bw_t2 * bw_rate_t2
        bw_range = ranges_str(self.workspace.bw_pages)
        
        binding_type = self.workspace._binding_var.get()
        binding_cost = self.workspace._calculate_binding_cost(num_color + num_bw)
        
        grand_total = color_cost + bw_cost_t1 + bw_cost_t2 + binding_cost
        
        # Items list
        items_frame = tk.Frame(receipt, bg="white")
        items_frame.pack(fill="x")
        
        row_idx = 0
        def add_item_row(desc, qty, rate, amt, range_text=None):
            nonlocal row_idx
            # Qty display
            qty_str = str(qty) if qty is not None else "-"
            # Rate display
            rate_str = f"₹{rate:.2f}" if rate is not None else "-"
            # Amount display
            amt_str = f"₹{amt:.2f}"
            
            # Row Widgets
            tk.Label(items_frame, text=desc, font=FB, fg=C["fg"], bg="white", width=22, anchor="w").grid(row=row_idx, column=0, sticky="w", pady=2)
            tk.Label(items_frame, text=qty_str, font=FB, fg=C["fg"], bg="white", width=10, anchor="center").grid(row=row_idx, column=1, sticky="w", pady=2)
            tk.Label(items_frame, text=rate_str, font=FB, fg=C["fg"], bg="white", width=12, anchor="e").grid(row=row_idx, column=2, sticky="e", pady=2)
            tk.Label(items_frame, text=amt_str, font=FB, fg=C["fg"], bg="white", width=14, anchor="e").grid(row=row_idx, column=3, sticky="e", pady=2)
            row_idx += 1
            
            if range_text and qty > 0:
                # Add a sub-row for pages range
                lbl = tk.Label(items_frame, text=f"   Pages: {range_text}", font=FS, fg=C["fg_dim"], bg="white", anchor="w")
                lbl.grid(row=row_idx, column=0, columnspan=4, sticky="w", pady=(0, 4))
                row_idx += 1

        # 1. Color Pages
        add_item_row("Color Pages", num_color, color_rate, color_cost, color_range)
        
        # 2. B/W Pages Tier 1
        add_item_row("B/W Pages (First 10)", num_bw_t1, bw_rate_t1, bw_cost_t1, bw_range if num_bw_t2 == 0 else None)
        
        # 3. B/W Pages Tier 2
        if num_bw_t2 > 0:
            add_item_row("B/W Pages (After 10)", num_bw_t2, bw_rate_t2, bw_cost_t2, bw_range)
        else:
            add_item_row("B/W Pages (After 10)", 0, bw_rate_t2, 0.0)
            
        # 4. Binding
        if binding_type != "None":
            add_item_row(f"Binding ({binding_type})", None, None, binding_cost)
        else:
            add_item_row("Binding (None)", None, None, 0.0)
            
        # Divider Line
        tk.Frame(receipt, height=1, bg=C["fg"], pady=0).pack(fill="x", pady=(10, 6))
        
        # Grand Total Row
        total_frame = tk.Frame(receipt, bg="white")
        total_frame.pack(fill="x")
        
        tk.Label(total_frame, text="TOTAL DUE:", font=_best_font(10, "bold"), fg=C["fg"], bg="white", width=22, anchor="w").grid(row=0, column=0, sticky="w")
        tk.Label(total_frame, text=str(num_color + num_bw), font=_best_font(10, "bold"), fg=C["fg"], bg="white", width=10, anchor="center").grid(row=0, column=1, sticky="w")
        tk.Label(total_frame, text="", bg="white", width=12).grid(row=0, column=2, sticky="w")
        tk.Label(total_frame, text=f"₹{grand_total:.2f}", font=_best_font(11, "bold"), fg=C["green"], bg="white", width=14, anchor="e").grid(row=0, column=3, sticky="e")
        
        # Close Button
        btn_frame = tk.Frame(self, bg=C["panel_bg"])
        btn_frame.pack(fill="x", padx=20, pady=(10, 15))
        tk.Button(btn_frame, text="Close", command=self.destroy,
                  font=FBT, fg=C["fg_inv"], bg=C["bw_acc"], relief="flat", padx=24, pady=8, cursor="hand2").pack(side="right")


# ══════════════════════════════════════════════════════════════════════════════
#  SETTINGS DIALOG
# ══════════════════════════════════════════════════════════════════════════════

class SettingsDialog(tk.Toplevel):
    def __init__(self, parent, app):
        super().__init__(parent)
        self.app = app
        self.title("Settings")
        self.configure(bg=C["panel_bg"])
        self.resizable(False, False)
        self.grab_set()
        self.transient(parent)
        
        # Load current settings
        cfg = load_cfg()
        self.settings = cfg.get("settings", DEFAULT_SETTINGS.copy())
        
        self._build()
        
        # Center on parent
        self.update_idletasks()
        x = parent.winfo_x() + (parent.winfo_width() - self.winfo_width()) // 2
        y = parent.winfo_y() + (parent.winfo_height() - self.winfo_height()) // 2
        self.geometry(f"+{x}+{y}")
    
    def _build(self):
        # Header
        hdr = tk.Frame(self, bg=C["hdr_bg"], height=48)
        hdr.pack(fill="x")
        hdr.pack_propagate(False)
        tk.Label(hdr, text="⚙  SETTINGS", font=FBG, fg=C["fg"], bg=C["hdr_bg"]).pack(side="left", padx=16, pady=12)
        
        # Body with tabs
        body = tk.Frame(self, bg=C["panel_bg"])
        body.pack(fill="both", expand=True, padx=16, pady=12)
        
        # Create notebook for tabs
        notebook = ttk.Notebook(body)
        notebook.pack(fill="both", expand=True)
        
        # Tab 1: Print Settings
        tab1 = tk.Frame(notebook, bg=C["panel_bg"])
        notebook.add(tab1, text="  Print  ")
        self._build_print_tab(tab1)
        
        # Tab 2: Performance Settings
        tab2 = tk.Frame(notebook, bg=C["panel_bg"])
        notebook.add(tab2, text="  Performance  ")
        self._build_performance_tab(tab2)
        
        # Tab 3: Defaults
        tab3 = tk.Frame(notebook, bg=C["panel_bg"])
        notebook.add(tab3, text="  Defaults  ")
        self._build_defaults_tab(tab3)
        
        # Tab 4: Pricing
        tab4 = tk.Frame(notebook, bg=C["panel_bg"])
        notebook.add(tab4, text="  Pricing  ")
        self._build_pricing_tab(tab4)
        
        # Buttons
        btn_frame = tk.Frame(self, bg=C["panel_bg"])
        btn_frame.pack(fill="x", padx=16, pady=(0, 12))
        
        tk.Button(btn_frame, text="Reset to Defaults", command=self._reset,
                  font=FB, fg=C["fg"], bg=C["btn"], relief="flat", padx=12, pady=6).pack(side="left")
        
        tk.Button(btn_frame, text="Cancel", command=self.destroy,
                  font=FBT, fg=C["fg"], bg=C["btn"], relief="flat", padx=12, pady=6).pack(side="right", padx=4)
        
        tk.Button(btn_frame, text="Save Settings", command=self._save,
                  font=FBT, fg=C["fg_inv"], bg=C["col_acc"], relief="flat", padx=12, pady=6).pack(side="right")
    
    def _build_print_tab(self, parent):
        container = tk.Frame(parent, bg=C["panel_bg"])
        container.pack(fill="both", expand=True, padx=12, pady=12)
        
        # Print Resolution
        row = 0
        tk.Label(container, text="Print Resolution (DPI):", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.print_dpi_var = tk.StringVar(value=str(self.settings.get("print_dpi", 300)))
        dpi_frame = tk.Frame(container, bg=C["panel_bg"])
        dpi_frame.grid(row=row, column=1, sticky="w", padx=8)
        for dpi in [150, 200, 300, 400, 600]:
            tk.Radiobutton(dpi_frame, text=str(dpi), variable=self.print_dpi_var, value=str(dpi),
                          font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                          activebackground=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Higher = better quality, slower", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Cleanup Delay
        row += 1
        tk.Label(container, text="Temp File Cleanup Delay:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.cleanup_delay_var = tk.IntVar(value=self.settings.get("cleanup_delay", 45))
        delay_frame = tk.Frame(container, bg=C["panel_bg"])
        delay_frame.grid(row=row, column=1, sticky="w", padx=8)
        tk.Spinbox(delay_frame, from_=10, to=300, width=8, textvariable=self.cleanup_delay_var,
                   font=FB, bg=C["btn"], fg=C["fg"], buttonbackground=C["btn"]).pack(side="left")
        tk.Label(delay_frame, text="seconds", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Time to wait before deleting temp print files", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Grayscale B/W
        row += 1
        self.grayscale_var = tk.BooleanVar(value=self.settings.get("grayscale_bw", True))
        tk.Checkbutton(container, text="Force grayscale on B/W prints", variable=self.grayscale_var,
                      font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                      activebackground=C["panel_bg"]).grid(row=row, column=0, columnspan=2, sticky="w", pady=8)
        tk.Label(container, text="Converts B/W pages to true grayscale", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Auto-save print settings
        row += 1
        self.auto_save_var = tk.BooleanVar(value=self.settings.get("auto_save_settings", True))
        tk.Checkbutton(container, text="Remember last print settings", variable=self.auto_save_var,
                      font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                      activebackground=C["panel_bg"]).grid(row=row, column=0, columnspan=2, sticky="w", pady=8)
        tk.Label(container, text="Auto-fill print dialog with last used values", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
    
    def _build_performance_tab(self, parent):
        container = tk.Frame(parent, bg=C["panel_bg"])
        container.pack(fill="both", expand=True, padx=12, pady=12)
        
        # Detection Quality
        row = 0
        tk.Label(container, text="Color Detection Quality:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.detection_quality_var = tk.DoubleVar(value=self.settings.get("detection_quality", 0.3))
        quality_frame = tk.Frame(container, bg=C["panel_bg"])
        quality_frame.grid(row=row, column=1, sticky="w", padx=8)
        for val, label in [(0.1, "Fast"), (0.3, "Normal"), (0.5, "High"), (1.0, "Maximum")]:
            tk.Radiobutton(quality_frame, text=label, variable=self.detection_quality_var, value=val,
                          font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                          activebackground=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Lower = faster analysis, less accurate", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Preview Quality
        row += 1
        tk.Label(container, text="Preview Rendering Quality:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.preview_quality_var = tk.DoubleVar(value=self.settings.get("preview_quality", 1.5))
        preview_frame = tk.Frame(container, bg=C["panel_bg"])
        preview_frame.grid(row=row, column=1, sticky="w", padx=8)
        for val, label in [(1.0, "Standard"), (1.5, "High"), (2.0, "Very High"), (3.0, "Maximum")]:
            tk.Radiobutton(preview_frame, text=label, variable=self.preview_quality_var, value=val,
                          font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                          activebackground=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Higher = sharper previews, more memory", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
    
    def _build_defaults_tab(self, parent):
        container = tk.Frame(parent, bg=C["panel_bg"])
        container.pack(fill="both", expand=True, padx=12, pady=12)
        
        # Default Paper Size
        row = 0
        tk.Label(container, text="Default Paper Size:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.paper_var = tk.StringVar(value=self.settings.get("default_paper", "A4 (210×297mm)"))
        ttk.Combobox(container, textvariable=self.paper_var, values=list(PAPER_SIZES.keys()), width=25, font=FB).grid(row=row, column=1, sticky="w", padx=8)
        
        # Default Orientation
        row += 1
        tk.Label(container, text="Default Orientation:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.orientation_var = tk.StringVar(value=self.settings.get("default_orientation", "Portrait"))
        orient_frame = tk.Frame(container, bg=C["panel_bg"])
        orient_frame.grid(row=row, column=1, sticky="w", padx=8)
        for orient in ["Portrait", "Landscape", "Auto"]:
            tk.Radiobutton(orient_frame, text=orient, variable=self.orientation_var, value=orient,
                          font=FB, fg=C["fg"], bg=C["panel_bg"], selectcolor=C["btn"],
                          activebackground=C["panel_bg"]).pack(side="left", padx=4)
        
        # Default Scale Mode
        row += 1
        tk.Label(container, text="Default Scale Mode:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        self.scale_var = tk.StringVar(value=self.settings.get("default_scale", "Fit to Page"))
        ttk.Combobox(container, textvariable=self.scale_var, 
                    values=["Fit to Page", "Actual Size (100%)", "Shrink to Fit", "Fill Page (Crop)"],
                    width=25, font=FB).grid(row=row, column=1, sticky="w", padx=8)
    
    def _build_pricing_tab(self, parent):
        """Build the pricing configuration tab"""
        container = tk.Frame(parent, bg=C["panel_bg"])
        container.pack(fill="both", expand=True, padx=12, pady=12)
        
        # Color Price
        row = 0
        tk.Label(container, text="Color Page Price:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        price_frame = tk.Frame(container, bg=C["panel_bg"])
        price_frame.grid(row=row, column=1, sticky="w", padx=8)
        self.color_price_var = tk.DoubleVar(value=self.settings.get("color_price", 15.0))
        tk.Label(price_frame, text="₹", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left")
        tk.Spinbox(price_frame, from_=0, to=1000, increment=0.5, width=8, textvariable=self.color_price_var,
                   font=FB, bg=C["btn"], fg=C["fg"], buttonbackground=C["btn"]).pack(side="left", padx=4)
        tk.Label(price_frame, text="per page", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Flat rate for color pages", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # B/W Price (First 10 pages)
        row += 1
        tk.Label(container, text="B/W First 10 Pages:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        bw_first_frame = tk.Frame(container, bg=C["panel_bg"])
        bw_first_frame.grid(row=row, column=1, sticky="w", padx=8)
        self.bw_price_first_var = tk.DoubleVar(value=self.settings.get("bw_price_first_10", 3.0))
        tk.Label(bw_first_frame, text="₹", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left")
        tk.Spinbox(bw_first_frame, from_=0, to=1000, increment=0.5, width=8, textvariable=self.bw_price_first_var,
                   font=FB, bg=C["btn"], fg=C["fg"], buttonbackground=C["btn"]).pack(side="left", padx=4)
        tk.Label(bw_first_frame, text="per page", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Price for pages 1-10", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # B/W Price (After 10 pages)
        row += 1
        tk.Label(container, text="B/W After 10 Pages:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        bw_after_frame = tk.Frame(container, bg=C["panel_bg"])
        bw_after_frame.grid(row=row, column=1, sticky="w", padx=8)
        self.bw_price_after_var = tk.DoubleVar(value=self.settings.get("bw_price_after_10", 2.0))
        tk.Label(bw_after_frame, text="₹", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left")
        tk.Spinbox(bw_after_frame, from_=0, to=1000, increment=0.5, width=8, textvariable=self.bw_price_after_var,
                   font=FB, bg=C["btn"], fg=C["fg"], buttonbackground=C["btn"]).pack(side="left", padx=4)
        tk.Label(bw_after_frame, text="per page", font=FB, fg=C["fg"], bg=C["panel_bg"]).pack(side="left", padx=4)
        tk.Label(container, text="Price for pages 11+", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Binding Settings
        row += 1
        tk.Frame(container, height=20, bg=C["panel_bg"]).grid(row=row, column=0)
        
        row += 1
        tk.Label(container, text="Binding Settings:", font=FBT, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=(12,4))
        
        row += 1
        tk.Label(container, text="Default Binding Type:", font=FB, fg=C["fg"], bg=C["panel_bg"]).grid(row=row, column=0, sticky="w", pady=8)
        binding_types = list(self.settings.get("binding_types", {}).keys())
        self.binding_var = tk.StringVar(value=self.settings.get("default_binding", "None"))
        ttk.Combobox(container, textvariable=self.binding_var, values=binding_types, width=25, font=FB).grid(row=row, column=1, sticky="w", padx=8)
        tk.Label(container, text="Default binding type for new prints", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        row += 1
        tk.Button(container, text="⚙ Edit Binding Prices", font=FB, fg=C["fg_inv"], bg=C["col_acc"],
                 relief="flat", padx=12, pady=6, cursor="hand2",
                 command=lambda: BindingSettingsDialog(self, self.app)).grid(row=row, column=0, columnspan=2, sticky="w", pady=8)
        tk.Label(container, text="Configure binding costs for different page ranges", font=FS, fg=C["fg_dim"], bg=C["panel_bg"]).grid(row=row, column=2, sticky="w", padx=8)
        
        # Example calculation
        row += 1
        tk.Frame(container, height=20, bg=C["panel_bg"]).grid(row=row, column=0)
        
        row += 1
        example_frame = tk.Frame(container, bg=C["bar_bg"], relief="solid", bd=1)
        example_frame.grid(row=row, column=0, columnspan=3, sticky="ew", pady=8)
        tk.Label(example_frame, text="💡 Example Pricing:", font=FBT, fg=C["fg"], bg=C["bar_bg"]).pack(anchor="w", padx=10, pady=(8,4))
        tk.Label(example_frame, text="• 5 color pages = ₹75.00  (5 × ₹15)", 
                font=FS, fg=C["fg_dim"], bg=C["bar_bg"]).pack(anchor="w", padx=20, pady=2)
        tk.Label(example_frame, text="• 8 B/W pages = ₹24.00  (8 × ₹3)", 
                font=FS, fg=C["fg_dim"], bg=C["bar_bg"]).pack(anchor="w", padx=20, pady=2)
        tk.Label(example_frame, text="• 15 B/W pages = ₹40.00  (10 × ₹3 + 5 × ₹2)", 
                font=FS, fg=C["fg_dim"], bg=C["bar_bg"]).pack(anchor="w", padx=20, pady=(2,8))
    
    def _save(self):
        """Save settings to config file"""
        cfg = load_cfg()
        current_settings = cfg.get("settings", {})
        
        # Always use the latest binding_types from app settings (in case they were edited in BindingSettingsDialog)
        binding_types = self.app.settings.get("binding_types", current_settings.get("binding_types", {}))
        
        current_settings.update({
            "print_dpi": int(self.print_dpi_var.get()),
            "cleanup_delay": self.cleanup_delay_var.get(),
            "detection_quality": self.detection_quality_var.get(),
            "preview_quality": self.preview_quality_var.get(),
            "default_paper": self.paper_var.get(),
            "default_orientation": self.orientation_var.get(),
            "default_scale": self.scale_var.get(),
            "grayscale_bw": self.grayscale_var.get(),
            "auto_save_settings": self.auto_save_var.get(),
            "color_price": self.color_price_var.get(),
            "bw_price_first_10": self.bw_price_first_var.get(),
            "bw_price_after_10": self.bw_price_after_var.get(),
            "default_binding": self.binding_var.get(),
            "binding_types": binding_types,
        })
        cfg["settings"] = current_settings
        
        if not save_cfg(cfg):
            messagebox.showerror("Save Error", 
                "Failed to save settings!\n\n"
                f"Config file: {CONFIG_FILE}\n\n"
                "Check that you have write permissions to this location.\n"
                "Your changes will be lost when you close the app.",
                parent=self)
            return
        
        # Update app settings
        self.app.settings = cfg["settings"]
        
        # Update price displays in the app
        self.app._update_prices()
        
        messagebox.showinfo("Settings Saved", "Settings have been saved and will be applied to new operations.", parent=self)
        self.destroy()
    
    def _reset(self):
        """Reset all settings to defaults"""
        if messagebox.askyesno("Reset Settings", "Reset all settings to default values?", parent=self):
            self.settings = DEFAULT_SETTINGS.copy()
            # Update all UI elements
            self.print_dpi_var.set(str(self.settings["print_dpi"]))
            self.cleanup_delay_var.set(self.settings["cleanup_delay"])
            self.detection_quality_var.set(self.settings["detection_quality"])
            self.preview_quality_var.set(self.settings["preview_quality"])
            self.paper_var.set(self.settings["default_paper"])
            self.orientation_var.set(self.settings["default_orientation"])
            self.scale_var.set(self.settings["default_scale"])
            self.grayscale_var.set(self.settings["grayscale_bw"])
            self.auto_save_var.set(self.settings["auto_save_settings"])
            self.color_price_var.set(self.settings["color_price"])
            self.bw_price_first_var.set(self.settings["bw_price_first_10"])
            self.bw_price_after_var.set(self.settings["bw_price_after_10"])
            self.binding_var.set(self.settings.get("default_binding", "None"))


# ══════════════════════════════════════════════════════════════════════════════
#  SHORTCUTS HELP
# ══════════════════════════════════════════════════════════════════════════════

class HelpDialog(tk.Toplevel):
    ITEMS = [
        ("FILE",     [("Ctrl+O","Open PDF"),("Ctrl+S","Save Colour PDF"),("Ctrl+⇧S","Save B/W PDF"),("Save Both","Save colour & B/W as two separate PDFs")]),
        ("EDIT",     [("Ctrl+Z","Undo"),("Ctrl+R","Rotate +90°"),("Ctrl+P","Print (Both)")]),
        ("PAGES",    [("A","Select All in panel"),("Esc","Deselect All"),
                       ("M","Move selected pages to other panel"),("Del","Delete selected pages"),("Space","Preview first selected"),
                       ("Right-click","Context menu: move, rotate, delete, preview")]),
        ("DRAG",     [("Drag thumb","Drop onto other panel to move pages"),
                       ("Drag selected","Click panel background to drag multiple selected pages"),
                       ("Drop zone","Target panel glows when valid drop"),
                       ("Drag PDF","Drag a PDF file from Explorer onto the app to open it"),
                       ("tkinterdnd2","pip install tkinterdnd2  to enable Explorer drag-drop")]),
        ("TOOLBAR",  [("Presets","Loose/Normal/Strict sensitivity presets"),
                       ("Apply","Re-analyze with current sliders"),
                       ("↩ Undo","Undo last page move or rotation"),
                       ("Cancel","Stop analysis mid-load")]),
        ("F1","Show this help"),
    ]
    def __init__(self,parent):
        super().__init__(parent); self.title("Shortcuts & Tips")
        self.configure(bg=C["panel_bg"]); self.resizable(False,False)
        self.transient(parent); self.grab_set(); self._build()
        self.update_idletasks()
        x=parent.winfo_x()+(parent.winfo_width()-self.winfo_width())//2
        y=parent.winfo_y()+(parent.winfo_height()-self.winfo_height())//2
        self.geometry(f"+{x}+{y}")

    def _build(self):
        tb=tk.Frame(self,bg=C["hdr_bg"],height=44); tb.pack(fill="x"); tb.pack_propagate(False)
        tk.Label(tb,text="⌨  KEYBOARD SHORTCUTS & TIPS",font=FH,fg=C["fg"],bg=C["hdr_bg"]).pack(side="left",padx=16,pady=12)
        body=tk.Frame(self,bg=C["panel_bg"]); body.pack(fill="both",expand=True,padx=16,pady=12)
        row=0
        for section,items in self.ITEMS:
            if isinstance(items,str):  # bare tip like F1
                tk.Label(body,text=section,font=("Courier New",8,"bold"),fg=C["yellow"],bg=C["panel_bg"]).grid(row=row,column=0,sticky="w",pady=(10,2)); row+=1
                tk.Label(body,text=items,font=FS,fg=C["fg_dim"],bg=C["panel_bg"]).grid(row=row,column=0,columnspan=2,sticky="w",pady=1); row+=1
                continue
            tk.Label(body,text=section,font=("Courier New",8,"bold"),fg=C["yellow"],bg=C["panel_bg"]).grid(row=row,column=0,sticky="w",pady=(10,2)); row+=1
            for key,desc in items:
                tk.Label(body,text=key,font=("Courier New",8,"bold"),fg=C["green"],bg=C["btn"],padx=6,pady=2,relief="flat").grid(row=row,column=0,sticky="w",pady=1,padx=(0,8))
                tk.Label(body,text=desc,font=FS,fg=C["fg_dim"],bg=C["panel_bg"]).grid(row=row,column=1,sticky="w",pady=1); row+=1
        tk.Button(body,text="Close",font=FBT,fg=C["fg"],bg=C["btn"],relief="flat",padx=16,pady=6,
                   cursor="hand2",command=self.destroy).grid(row=row,column=0,columnspan=2,pady=(18,4))


# ══════════════════════════════════════════════════════════════════════════════
#  MAIN APP
# ══════════════════════════════════════════════════════════════════════════════

class PDFWorkspace(tk.Frame):
    def __init__(self, parent, app, path=None):
        super().__init__(parent, bg=C["bg"])
        self.app = app
        self.doc=None; self.pdf_path=None
        self.color_pages=[]; self.bw_pages=[]
        self.page_data={}        # {pn: {pil, is_color, pct}}
        self.page_rots={}        # {pn: degrees}
        self._undo=[]
        self.settings = app.settings
        self._q=queue.Queue(); self._stop=threading.Event()
        self._zoom_key=DEFAULT_ZOOM; self._view="grid"

        cfg=load_cfg()
        self.sat_var=tk.DoubleVar(value=cfg.get("sat",0.12))
        self.px_var =tk.DoubleVar(value=cfg.get("px", 0.5))

        self._style(); self._ui(); self._keys()
        self.after(100,self._poll)
        
        if path:
            self.after(100, lambda: self._load(path))

    # ── style ─────────────────────────────────────────────────────────────────

    def _style(self):
        st=ttk.Style(self); st.theme_use("clam")
        st.configure("TScrollbar",
                      background=C["btn"], troughcolor=C["panel_bg"],
                      bordercolor=C["sep"], arrowcolor=C["fg_dim"],
                      relief="flat", gripcount=0)
        st.map("TScrollbar",
               background=[("active",C["btn_hov"]),("pressed",C["btn_act"])])
        st.configure("TCombobox",
                      fieldbackground="white", background=C["btn"],
                      foreground=C["fg"], selectbackground=C["sel_bg"],
                      selectforeground=C["fg"], bordercolor=C["sep"],
                      relief="flat")
        st.configure("TScale",
                      background=C["tb2_bg"], troughcolor=C["sep"],
                      sliderlength=12, sliderrelief="flat")
        st.configure("TProgressbar",
                      background=C["col_acc"], troughcolor=C["sep"],
                      bordercolor=C["sep"], thickness=3)

    # ── UI ────────────────────────────────────────────────────────────────────

    def _ui(self):
        self._tb1(); self._tb2()
        body=tk.Frame(self,bg=C["bg"]); body.pack(fill="both",expand=True,padx=2,pady=(0,2))
        self.color_panel=ThumbPanel(body,"color",self); self.color_panel.pack(side="left",fill="both",expand=True)
        self._center(body)
        self.bw_panel=ThumbPanel(body,"bw",self); self.bw_panel.pack(side="right",fill="both",expand=True)
        self._statusbar()
        self._setup_file_drop()

    # ── Toolbar 1 ─────────────────────────────────────────────────────────────

    def _tb1(self):
        tb=tk.Frame(self,bg=C["hdr_bg"],height=52); tb.pack(fill="x"); tb.pack_propagate(False)

        # Adobe-style logo block (red rectangle + text like Acrobat)
        logo_f=tk.Frame(tb,bg="#cc0000",padx=10,pady=0); logo_f.pack(side="left",fill="y")
        tk.Label(logo_f,text="A",font=("Georgia",18,"bold"),
                  fg="white",bg="#cc0000").pack(expand=True)

        tk.Label(tb,text="PDF Split & Print",font=_best_font(11,"bold"),
                  fg="white",bg=C["hdr_bg"]).pack(side="left",padx=(12,4),pady=14)

        tk.Frame(tb,width=1,bg="#555555").pack(side="left",fill="y",pady=10)

        # Helper — toolbar button in Acrobat style (dark bg, white text)
        def tb_btn(parent, text, cmd, tip, accent=False):
            bg = "#cc0000" if accent else "#3c3c3c"
            hov= "#aa0000" if accent else "#505050"
            b=tk.Button(parent,text=text,command=cmd,font=FS,
                         fg="white",bg=bg,activebackground=hov,
                         activeforeground="white",
                         relief="flat",bd=0,padx=10,pady=7,cursor="hand2")
            b.pack(side="left",padx=2,pady=8)
            ToolTip(b,tip); return b

        # Open + recent
        of=tk.Frame(tb,bg=C["hdr_bg"]); of.pack(side="left",padx=(6,0))
        tk.Button(of,text="Open",command=self._open,font=FS,
                   fg="white",bg="#3c3c3c",activebackground="#505050",
                   activeforeground="white",
                   relief="flat",bd=0,padx=10,pady=7,cursor="hand2").pack(side="left",pady=8)
        rb=tk.Button(of,text="▾",command=self._recent_menu,font=FS,
                      fg="#aaaaaa",bg="#3c3c3c",activebackground="#505050",
                      relief="flat",bd=0,padx=5,pady=7,cursor="hand2")
        rb.pack(side="left",padx=(1,0),pady=8); ToolTip(rb,"Recent files")

        for txt,cmd,acc,tip in [
            ("Re-analyze",   self._reanalyze,  False, "Re-analyze with current sensitivity"),
            ("Save Color",   self._save_color,  False, "Save color pages as PDF  [Ctrl+S]"),
            ("Save B/W",     self._save_bw,     False, "Save B/W pages as PDF  [Ctrl+Shift+S]"),
            ("Save Both",    self._save_both,   False, "Save color & B/W as two separate PDFs"),
            ("Open Color PDF", self._open_color_acrobat, False, "Open color pages in Acrobat"),
            ("Open B/W PDF",   self._open_bw_acrobat,    False, "Open B/W pages in Acrobat"),
            ("Merge PDF",    self._merge,       False, "Merge all pages into one ordered PDF"),
            ("Print Both",   self._print_both, True,  "Print to both printers  [Ctrl+P]"),
            ("Settings",     self._settings,    False, "Configure app settings"),
            ("Help  F1",     self._help,        False, "Keyboard shortcuts & tips  [F1]"),
        ]:
            tb_btn(tb,txt,cmd,tip,acc)

        # Cancel + progress (right side)
        self.prog_v=tk.DoubleVar(value=0)
        self.prog_bar=ttk.Progressbar(tb,variable=self.prog_v,maximum=100,
                                       length=120,mode="determinate")
        self.prog_bar.pack(side="right",padx=(4,10),pady=20)
        self.prog_lbl=tk.Label(tb,text="",font=FS,fg="#aaaaaa",bg=C["hdr_bg"])
        self.prog_lbl.pack(side="right",padx=2)

        self._cancel_btn=tk.Button(tb,text="✕ Cancel",command=self._cancel,font=FS,
                                    fg="#aaaaaa",bg="#3c3c3c",relief="flat",bd=0,
                                    padx=8,pady=7,cursor="hand2")
        self._cancel_btn.pack_forget()
        ToolTip(self._cancel_btn,"Cancel analysis")

    # ── Toolbar 2 ─────────────────────────────────────────────────────────────

    def _tb2(self):
        tb=tk.Frame(self,bg=C["tb2_bg"],height=36); tb.pack(fill="x", pady=(0,1)); tb.pack_propagate(False)

        def L(t,w=None):
            kw={"width":w} if w else {}
            return tk.Label(tb,text=t,font=FS,fg=C["fg_dim"],bg=C["tb2_bg"],**kw)
        def sep():
            tk.Frame(tb,width=1,bg=C["sep"]).pack(side="left",fill="y",pady=5,padx=5)

        tk.Frame(tb,width=8,bg=C["tb2_bg"]).pack(side="left")

        # Presets
        L("🎯 DETECT:").pack(side="left",pady=8)
        self._pbtn={}
        for name,(s,p) in SENS_PRESETS.items():
            b=tk.Button(tb,text=name,font=FT,fg=C["fg"],bg=C["btn"],relief="flat",bd=0,
                         padx=7,pady=3,cursor="hand2",command=lambda n=name:self._preset(n))
            b.pack(side="left",padx=2,pady=8); self._pbtn[name]=b
            ToolTip(b,f"{name}: sat={s:.2f}, px={p:.1f}%")
        self._upd_presets()

        # Fine sliders
        L("  Sat:").pack(side="left",padx=(6,2))
        ss=ttk.Scale(tb,from_=0.04,to=0.30,variable=self.sat_var,orient="horizontal",length=80,command=self._sens)
        ss.pack(side="left",pady=8)
        self._slbl=L(f"{self.sat_var.get():.2f}",w=4); self._slbl.pack(side="left",padx=(2,6))
        L("Px%:").pack(side="left",padx=(0,2))
        ps=ttk.Scale(tb,from_=0.1,to=5.0,variable=self.px_var,orient="horizontal",length=80,command=self._sens)
        ps.pack(side="left",pady=8)
        self._plbl=L(f"{self.px_var.get():.1f}",w=4); self._plbl.pack(side="left",padx=(2,4))
        ToolTip(ss,"Pixel saturation threshold (lower → more sensitive to colour)")
        ToolTip(ps,"Min % colour pixels to call page colour (lower → more pages detected as colour)")
        tk.Button(tb,text="Apply",font=FT,fg=C["fg"],bg=C["btn"],relief="flat",bd=0,
                   padx=6,pady=3,cursor="hand2",command=self._reanalyze).pack(side="left",padx=(4,0),pady=8)

        sep()

        # Zoom
        L("🔍 ZOOM:").pack(side="left",padx=(0,4))
        self._zbtn={}
        for k in ZOOM_LEVELS:
            b=tk.Button(tb,text=k,font=FT,fg=C["fg"],
                         bg=C["btn_act"] if k==DEFAULT_ZOOM else C["btn"],
                         relief="flat",bd=0,padx=7,pady=3,cursor="hand2",
                         command=lambda k=k:self._zoom(k))
            b.pack(side="left",padx=2,pady=8); self._zbtn[k]=b

        sep()

        # View
        L("VIEW:").pack(side="left",padx=(0,4))
        self._vg=tk.Button(tb,text="⊞ Grid",font=FT,fg=C["fg"],bg=C["btn_act"],
                            relief="flat",bd=0,padx=7,pady=3,cursor="hand2",
                            command=lambda:self._view_mode("grid"))
        self._vg.pack(side="left",padx=2,pady=8)
        self._vl=tk.Button(tb,text="☰ List",font=FT,fg=C["fg"],bg=C["btn"],
                            relief="flat",bd=0,padx=7,pady=3,cursor="hand2",
                            command=lambda:self._view_mode("list"))
        self._vl.pack(side="left",padx=2,pady=8)

        sep()

        tk.Button(tb,text="↩ Undo [Ctrl+Z]",font=FT,fg=C["fg"],bg=C["btn"],
                   relief="flat",bd=0,padx=8,pady=3,cursor="hand2",
                   command=self._do_undo).pack(side="left",padx=2,pady=8)

    # ── Center column ─────────────────────────────────────────────────────────

    # ── Center column ─────────────────────────────────────────────────────────
    _CTR_W = 140   # expanded width

    def _center(self, parent):
        """Responsive collapsible tools panel — scrolls when window is short."""
        self._ctr_expanded = True

        wrapper = tk.Frame(parent, bg=C["center_bg"])
        wrapper.pack(side="left", fill="y")
        tk.Frame(wrapper, width=1, bg=C["sep"]).pack(side="left", fill="y")
        tk.Frame(wrapper, width=1, bg=C["sep"]).pack(side="right", fill="y")

        # ── Collapse tab ──────────────────────────────────────────────────
        tab = tk.Frame(wrapper, bg=C["sep"], width=10, cursor="hand2")
        tab.pack(side="right", fill="y")
        self._ctr_arrow = tk.Label(tab, text="◂", font=_best_font(8),
                                    fg="#888", bg=C["sep"], cursor="hand2")
        self._ctr_arrow.place(relx=0.5, rely=0.5, anchor="center")
        for w in (tab, self._ctr_arrow):
            w.bind("<Button-1>", lambda e: self._toggle_center())
        ToolTip(tab, "Collapse / expand tools panel")

        # ── Scrollable container ──────────────────────────────────────────
        self._ctr_outer = tk.Frame(wrapper, bg=C["center_bg"], width=self._CTR_W)
        self._ctr_outer.pack(side="left", fill="both", expand=True)
        self._ctr_outer.pack_propagate(False)

        cv = tk.Canvas(self._ctr_outer, bg=C["center_bg"], highlightthickness=0, bd=0)
        cv.pack(side="left", fill="both", expand=True)
        vsb = ttk.Scrollbar(self._ctr_outer, orient="vertical", command=cv.yview)
        cv.configure(yscrollcommand=vsb.set)

        def _upd_vsb(e=None):
            lo, hi = cv.yview()
            if lo > 0.001 or hi < 0.999: vsb.pack(side="right", fill="y")
            else: vsb.pack_forget()

        f = tk.Frame(cv, bg=C["center_bg"])
        _cwin = cv.create_window((0, 0), window=f, anchor="nw")
        f.bind("<Configure>", lambda e: (cv.configure(scrollregion=cv.bbox("all")), _upd_vsb()))
        cv.bind("<Configure>", lambda e: cv.itemconfig(_cwin, width=e.width))
        for w in (cv, f):
            w.bind("<MouseWheel>", lambda e: cv.yview_scroll(int(-e.delta/120), "units"))
            w.bind("<Button-4>",   lambda e: cv.yview_scroll(-1, "units"))
            w.bind("<Button-5>",   lambda e: cv.yview_scroll(1, "units"))

        # ── Layout helpers ────────────────────────────────────────────────
        def sp(h=4):
            tk.Frame(f, height=h, bg=C["center_bg"]).pack(fill="x")

        def sec(label):
            tk.Frame(f, height=1, bg=C["sep"]).pack(fill="x", pady=(8,0))
            tk.Label(f, text=label, font=_best_font(7,"bold"), fg=C["fg_dim"],
                      bg=C["center_bg"], anchor="w").pack(fill="x", padx=8, pady=(2,1))

        def btn(icon, label, cmd, tip, cfg=None, fg=C["fg"], bg=C["btn"]):
            """Compact two-part button: coloured icon block + label."""
            if cfg == "color": fg, bg = C["fg_inv"], C["col_acc"]
            elif cfg == "bw":  fg, bg = C["fg_inv"], C["bw_acc"]
            elif cfg == "both": fg, bg = C["fg_inv"], "#c0185e"
            hov = ("#a00000" if bg==C["col_acc"] else
                   "#0d55cc" if bg==C["bw_acc"]  else
                   "#9e1050" if bg=="#c0185e"     else C["btn_hov"])

            row = tk.Frame(f, bg=bg, cursor="hand2")
            row.pack(fill="x", padx=6, pady=1)
            if icon:
                ik = tk.Label(row, text=icon, font=_best_font(9), fg=fg, bg=bg, width=2)
                ik.pack(side="left", padx=(4,0), pady=3)
            lk = tk.Label(row, text=label, font=FS, fg=fg, bg=bg, anchor="w")
            lk.pack(side="left", padx=4, pady=3, fill="x", expand=True)

            children = [row, lk] + ([ik] if icon else [])

            def _click(e): cmd()
            def _enter(e):
                for w in children:
                    try: w.configure(bg=hov)
                    except: pass
            def _leave(e):
                for w in children:
                    try: w.configure(bg=bg)
                    except: pass
            for w in children:
                w.bind("<Button-1>", _click)
                w.bind("<Enter>", _enter)
                w.bind("<Leave>", _leave)
            ToolTip(row, tip)
            return row

        # ── MOVE PAGES ───────────────────────────────────────────────────
        sp(8)
        sec("MOVE PAGES")
        # Removed "All → Color" button as requested
        btn("◀",  "Sel → Color",    self.sel_to_color, "Move selected to Color  [M]")
        btn("▶",  "Sel → B/W",      self.sel_to_bw,    "Move selected to B/W  [M]")
        btn("▶▶", "All → B/W",      self.all_to_bw,    "Move ALL to B/W panel",       "bw")
        
        # ── DELETE ───────────────────────────────────────────────────────
        sp(); sec("DELETE")
        # Red delete button with warning style
        delete_row = tk.Frame(f, bg="#d32f2f", cursor="hand2")
        delete_row.pack(fill="x", padx=6, pady=1)
        delete_icon = tk.Label(delete_row, text="🗑", font=_best_font(9), fg="white", bg="#d32f2f", width=2)
        delete_icon.pack(side="left", padx=(4,0), pady=3)
        delete_label = tk.Label(delete_row, text="Delete Selected", font=FS, fg="white", bg="#d32f2f", anchor="w")
        delete_label.pack(side="left", padx=4, pady=3, fill="x", expand=True)
        
        def delete_click(e): self._delete_selected()
        def delete_enter(e):
            for w in [delete_row, delete_icon, delete_label]:
                try: w.configure(bg="#b71c1c")
                except: pass
        def delete_leave(e):
            for w in [delete_row, delete_icon, delete_label]:
                try: w.configure(bg="#d32f2f")
                except: pass
        
        for w in [delete_row, delete_icon, delete_label]:
            w.bind("<Button-1>", delete_click)
            w.bind("<Enter>", delete_enter)
            w.bind("<Leave>", delete_leave)
        ToolTip(delete_row, "Delete selected pages permanently  [Del]")

        # ── ROTATE ───────────────────────────────────────────────────────
        sp(); sec("ROTATE")
        btn("↻", "+90°",  lambda: self.rotate_sel(90),   "Rotate CW  [Ctrl+R]")
        btn("↺", "−90°",  lambda: self.rotate_sel(-90),  "Rotate CCW")
        btn("↕", "180°",  lambda: self.rotate_sel(180),  "Flip 180°")

        # ── PRINT ────────────────────────────────────────────────────────
        sp(); sec("PRINT")
        btn("🖨", "Color Only",  self._print_color, "Print color pages",          "color")
        btn("🖨", "B/W Only",    self._print_bw,    "Print B/W pages",            "bw")
        btn("🖨", "Print Both",  self._print_both,  "Print both  [Ctrl+P]",       "both")
        
        # ── PRICE MODE SELECTOR ──────────────────────────────────────────
        sp(2)
        mode_frame = tk.Frame(f, bg=C["center_bg"])
        mode_frame.pack(fill="x", padx=6, pady=(2, 4))
        
        tk.Label(mode_frame, text="Paper Type:", font=FS, fg=C["fg_dim"], 
                bg=C["center_bg"]).pack(anchor="w", padx=2)
        
        self._price_mode_var = tk.StringVar(value=self.settings.get("active_price_mode", "Regular Paper"))
        mode_combo = ttk.Combobox(mode_frame, textvariable=self._price_mode_var,
                                   values=list(self.settings.get("price_modes", {}).keys()),
                                   width=18, font=FS, state="readonly")
        mode_combo.pack(fill="x", padx=2, pady=2)
        mode_combo.bind("<<ComboboxSelected>>", lambda e: self._switch_price_mode())
        ToolTip(mode_combo, "Switch between different paper pricing modes")
        
        # Edit price modes button
        edit_btn = tk.Button(mode_frame, text="⚙ Manage Price Modes", font=FT, 
                           fg=C["fg"], bg=C["btn"], relief="flat", bd=0,
                           padx=4, pady=2, cursor="hand2",
                           command=self._manage_price_modes)
        edit_btn.pack(fill="x", padx=2, pady=(0, 2))
        ToolTip(edit_btn, "Add, edit, or delete price modes")
        
        # ── BINDING TYPE ────────────────────────────────────────────────
        sp(1)
        binding_frame = tk.Frame(f, bg=C["center_bg"])
        binding_frame.pack(fill="x", padx=6, pady=(4, 2))
        
        tk.Label(binding_frame, text="Binding Type:", font=FS, fg=C["fg_dim"], 
                bg=C["center_bg"]).pack(anchor="w", padx=2, pady=(0, 2))
        
        self._binding_var = tk.StringVar(value=self.settings.get("default_binding", "None"))
        binding_combo = ttk.Combobox(binding_frame, textvariable=self._binding_var,
                                     values=list(self.settings.get("binding_types", {}).keys()),
                                     width=18, font=FS, state="readonly")
        binding_combo.pack(fill="x", padx=2, pady=2)
        binding_combo.bind("<<ComboboxSelected>>", lambda e: self._on_binding_changed())
        ToolTip(binding_combo, "Select binding type - cost calculated automatically")
        
        # ── OPEN BOTH ────────────────────────────────────────────────────
        sp(); sec("OPEN IN ACROBAT")
        # Bigger "Open Both" button
        open_both_row = tk.Frame(f, bg="#0066cc", cursor="hand2")
        open_both_row.pack(fill="x", padx=6, pady=3)
        icon_lbl = tk.Label(open_both_row, text="📄", font=_best_font(11), fg="white", bg="#0066cc", width=2)
        icon_lbl.pack(side="left", padx=(6,0), pady=5)
        text_lbl = tk.Label(open_both_row, text="Open Both PDFs", font=_best_font(10, "bold"), 
                           fg="white", bg="#0066cc", anchor="w")
        text_lbl.pack(side="left", padx=6, pady=5, fill="x", expand=True)
        
        def open_both_hover_in(e):
            for w in [open_both_row, icon_lbl, text_lbl]:
                try: w.configure(bg="#0052a3")
                except: pass
        
        def open_both_hover_out(e):
            for w in [open_both_row, icon_lbl, text_lbl]:
                try: w.configure(bg="#0066cc")
                except: pass
        
        def open_both_click(e):
            self._open_both_acrobat()
        
        for w in [open_both_row, icon_lbl, text_lbl]:
            w.bind("<Button-1>", open_both_click)
            w.bind("<Enter>", open_both_hover_in)
            w.bind("<Leave>", open_both_hover_out)
        ToolTip(open_both_row, "Open color and B/W PDFs separately in Acrobat")
        
        sp(16)

    def _toggle_center(self):
        self._ctr_expanded = not self._ctr_expanded
        if self._ctr_expanded:
            self._ctr_outer.pack(side="left", fill="both", expand=True)
            self._ctr_arrow.configure(text="◂")
        else:
            self._ctr_outer.pack_forget()
            self._ctr_arrow.configure(text="▸")

    # ── OS File Drag-and-Drop (from Explorer / Finder) ───────────────────────

    def _setup_file_drop(self):
        """Register the whole window and both panels to accept PDF drops from the OS."""
        if HAS_DND:
            for widget in (self.color_panel, self.bw_panel,
                           self.color_panel.canvas, self.bw_panel.canvas):
                try:
                    widget.drop_target_register(DND_FILES)
                    widget.dnd_bind("<<Drop>>", self._on_file_drop)
                    widget.dnd_bind("<<DragEnter>>", self._on_drag_enter)
                    widget.dnd_bind("<<DragLeave>>", self._on_drag_leave)
                except Exception:
                    pass

    def _on_drag_enter(self, e):
        """Highlight panels when a PDF is dragged over the window."""
        for p in [self.color_panel, self.bw_panel]:
            try:
                p.configure(bg=C["drop_glow"],
                             highlightbackground=C["sel_bdr"], highlightthickness=2)
                p.canvas.configure(bg=C["drop_glow"])
            except: pass

    def _on_drag_leave(self, e):
        for p in [self.color_panel, self.bw_panel]:
            try:
                p.configure(bg=C["panel_bg"],
                             highlightbackground=C["panel_border"], highlightthickness=1)
                p.canvas.configure(bg=C["canvas_bg"])
            except: pass

    def _on_file_drop(self, e):
        """Handle PDF files dropped from OS file manager (Explorer/Finder)."""
        self.configure(bg=C["bg"])
        paths = self._parse_drop_data(e.data)
        pdfs = [p for p in paths if p.lower().endswith(".pdf") and os.path.isfile(p)]
        if not pdfs:
            self._status("Drop ignored — only PDF files are supported")
            return
        if len(pdfs) > 1:
            self._status(f"{len(pdfs)} PDFs dropped — opening first: {os.path.basename(pdfs[0])}")
        for path in pdfs:
            self.app.add_tab(path)

    @staticmethod
    def _parse_drop_data(data):
        """
        Parse the path string returned by tkinterdnd2.
        Format on Windows:  {C:/path with spaces/file.pdf} {C:/other.pdf}
                            or plain: C:/simple.pdf
        """
        import re
        data = data.strip()
        # Extract paths inside braces (handles spaces in filenames)
        braced = re.findall(r'\{([^}]+)\}', data)
        if braced:
            return braced
        # No braces — could be a single path (possibly with spaces if no other files)
        if data:
            return [data]
        return []

    # ── Status bar ────────────────────────────────────────────────────────────

    def _statusbar(self):
        tk.Frame(self, height=1, bg=C["sep"]).pack(fill="x", side="bottom")
        sb = tk.Frame(self, bg=C["status_bg"], height=26)
        sb.pack(fill="x", side="bottom"); sb.pack_propagate(False)
        self._sv = tk.StringVar(value="Ready")
        tk.Label(sb, textvariable=self._sv, font=FS,
                  fg=C["fg_dim"], bg=C["status_bg"],
                  anchor="w").pack(side="left", padx=12, pady=4)
        right = tk.Frame(sb, bg=C["status_bg"])
        right.pack(side="right", padx=10, pady=3)
        self._col_stat = tk.Label(right, text="Color: 0p", font=FS,
                                   fg=C["col_acc"], bg=C["status_bg"])
        self._col_stat.pack(side="left")
        tk.Label(right, text="  |  ", font=FS,
                  fg="#aaaaaa", bg=C["status_bg"]).pack(side="left")
        self._bw_stat = tk.Label(right, text="B/W: 0p", font=FS,
                                  fg=C["bw_acc"], bg=C["status_bg"])
        self._bw_stat.pack(side="left")
        tk.Label(right, text="  |  ", font=FS,
                  fg="#aaaaaa", bg=C["status_bg"]).pack(side="left")
        self._total_pages_stat = tk.Label(right, text="Total: 0p", font=FS,
                                           fg=C["fg_dim"], bg=C["status_bg"])
        self._total_pages_stat.pack(side="left")
        self._statsv = tk.StringVar(value="")

        # Total price display
        lbl_amount = tk.Label(right, text="  |  AMOUNT:", font=_best_font(8, "bold"),
                              fg=C["fg_dim"], bg=C["status_bg"], cursor="hand2")
        lbl_amount.pack(side="left", padx=(10,2))
        self._total_price_lbl = tk.Label(right, text="₹0.00", font=_best_font(9, "bold"),
                                         fg=C["green"], bg=C["status_bg"], cursor="hand2")
        self._total_price_lbl.pack(side="left")

        for w in (lbl_amount, self._total_price_lbl):
            w.bind("<Button-1>", lambda e: self._show_bill_details())
        ToolTip(lbl_amount, "Click to view detailed bill breakdown")
        ToolTip(self._total_price_lbl, "Click to view detailed bill breakdown")
    def _show_bill_details(self):
        """Show a detailed bill breakdown dialog."""
        BillDialog(self, self)

    # ── Keyboard ──────────────────────────────────────────────────────────────

    def _keys(self):
        self.bind("<Control-o>",     lambda e:self._open())
        self.bind("<Control-O>",     lambda e:self._open())
        self.bind("<Control-z>",     lambda e:self._do_undo())
        self.bind("<Control-Z>",     lambda e:self._do_undo())
        self.bind("<Control-p>",     lambda e:self._print_both())
        self.bind("<Control-P>",     lambda e:self._print_both())
        self.bind("<Control-r>",     lambda e:self.rotate_sel(90))
        self.bind("<Control-R>",     lambda e:self.rotate_sel(90))
        self.bind("<Control-s>",     lambda e:self._save_color())
        self.bind("<Control-S>",     lambda e:self._save_bw())
        self.bind("<Escape>",        lambda e:self._clear())
        self.bind("<space>",         lambda e:self._preview_focus())
        self.bind("<Control-w>",     lambda e:self.app.close_tab(self.app.notebook.index(self)))
        self.bind("<a>",             lambda e:self._sel_all())
        self.bind("<A>",             lambda e:self._sel_all())
        self.bind("<Delete>",        lambda e:self._delete_selected())
        self.bind("<m>",             lambda e:self._move_focus())
        self.bind("<M>",             lambda e:self._move_focus())
        self.bind("<F1>",            lambda e:self._help())

    def _preview_focus(self):
        for p in [self.color_panel,self.bw_panel]:
            s=p.get_sel_pages()
            if s: self.preview_page(s[0]); return

    def _sel_all(self):
        for p in [self.color_panel,self.bw_panel]:
            if p.selected: p.select_all(); return
        self.color_panel.select_all()

    def _move_focus(self):
        if self.color_panel.selected: self.sel_to_bw()
        elif self.bw_panel.selected:  self.sel_to_color()

    # ── Status ────────────────────────────────────────────────────────────────

    def _status(self,msg): self._sv.set(msg); self.update_idletasks()

    def _upd_stats(self):
        nc=len(self.color_pages); nb=len(self.bw_pages); tot=nc+nb
        self._statsv.set(f"Total: {tot}p  |  Color: {nc}p  |  B/W: {nb}p")
        try: self._col_stat.configure(text=f"Color: {nc}p")
        except: pass
        try: self._bw_stat.configure(text=f"B/W: {nb}p")
        except: pass
        try: self._total_pages_stat.configure(text=f"Total: {tot}p")
        except: pass
        
        # Update prices
        self._update_prices()
    
    # ── Pricing ───────────────────────────────────────────────────────────────
    
    def _calculate_panel_price(self, panel_type, num_pages):
        """Calculate price for a panel based on number of pages"""
        if num_pages == 0:
            return 0.0
        
        if panel_type == "color":
            # Color: flat rate per page
            price_per_page = self.settings.get("color_price", 15.0)
            return num_pages * price_per_page
        else:
            # B/W: tiered pricing
            first_10_price = self.settings.get("bw_price_first_10", 3.0)
            after_10_price = self.settings.get("bw_price_after_10", 2.0)
            
            if num_pages <= 10:
                return num_pages * first_10_price
            else:
                # First 10 pages at first_10_price, rest at after_10_price
                return (10 * first_10_price) + ((num_pages - 10) * after_10_price)
    
    def _calculate_binding_cost(self, total_pages):
        """Calculate binding cost based on total pages and selected binding type"""
        if total_pages == 0:
            return 0.0
        
        binding_type = self._binding_var.get()
        binding_types = self.settings.get("binding_types", {})
        
        if binding_type not in binding_types:
            return 0.0
        
        prices = binding_types[binding_type]
        
        # Find the appropriate price range
        if total_pages <= 50:
            return prices.get("1-50", 0)
        elif total_pages <= 100:
            return prices.get("51-100", 0)
        elif total_pages <= 150:
            return prices.get("101-150", 0)
        elif total_pages <= 200:
            return prices.get("151-200", 0)
        else:
            return prices.get("201-250", 0)
    
    def _update_prices(self):
        """Update all price displays"""
        # Calculate individual panel prices
        color_price = self._calculate_panel_price("color", len(self.color_pages))
        bw_price = self._calculate_panel_price("bw", len(self.bw_pages))
        total_pages = len(self.color_pages) + len(self.bw_pages)
        binding_cost = self._calculate_binding_cost(total_pages)
        total_price = color_price + bw_price + binding_cost
        
        # Update total price label in status bar
        self._total_price_lbl.configure(text=f"₹{total_price:.2f}")
        # Update individual panel prices
        try:
            self.color_panel._info()
        except:
            pass
        
        try:
            self.bw_panel._info()
        except:
            pass
    
    def _switch_price_mode(self):
        """Switch to a different price mode"""
        mode_name = self._price_mode_var.get()
        price_modes = self.settings.get("price_modes", {})
        
        if mode_name in price_modes:
            mode = price_modes[mode_name]
            # Update current pricing
            self.settings["color_price"] = mode["color_price"]
            self.settings["bw_price_first_10"] = mode["bw_price_first_10"]
            self.settings["bw_price_after_10"] = mode["bw_price_after_10"]
            self.settings["active_price_mode"] = mode_name
            
            # Save to config
            cfg = load_cfg()
            cfg["settings"] = self.settings
            if not save_cfg(cfg):
                messagebox.showwarning("Save Warning", 
                    f"Failed to save price mode change!\n\n"
                    f"Mode switched to '{mode_name}' for this session only.\n"
                    f"Changes will be lost when you close the app.\n\n"
                    f"Config file: {CONFIG_FILE}")
            
            # Update prices display
            self._update_prices()
            self._status(f"Switched to {mode_name} pricing")
    
    def _on_binding_changed(self):
        """Handle binding type change - calculate cost automatically"""
        binding_type = self._binding_var.get()
        # Save default binding choice
        self.settings["default_binding"] = binding_type
        cfg = load_cfg()
        cfg["settings"] = self.settings
        save_cfg(cfg)
        # Update prices with new binding cost
        self._update_prices()
    
    def _manage_price_modes(self):
        """Open dialog to manage price modes"""
        PriceModesDialog(self, self)
    
    def _refresh_price_mode_selector(self):
        """Refresh the price mode dropdown after changes"""
        try:
            price_modes = self.settings.get("price_modes", {})
            mode_names = list(price_modes.keys())
            
            # Update the mode variable if current mode doesn't exist
            current = self._price_mode_var.get()
            if current not in mode_names and mode_names:
                self._price_mode_var.set(mode_names[0])
            
            # Rebuild the center panel to refresh the combobox
            # Just update the values for now - a full rebuild would be complex
            # Find and update combobox values directly
            def find_and_update(widget):
                for child in widget.winfo_children():
                    if isinstance(child, ttk.Combobox):
                        try:
                            if str(child.cget("textvariable")) == str(self._price_mode_var):
                                child.configure(values=mode_names)
                                return True
                        except:
                            pass
                    if find_and_update(child):
                        return True
                return False
            
            find_and_update(self)
        except:
            pass

    # ── Sensitivity ───────────────────────────────────────────────────────────

    def _preset(self,name):
        s,p=SENS_PRESETS[name]; self.sat_var.set(s); self.px_var.set(p)
        self._slbl.configure(text=f"{s:.2f}"); self._plbl.configure(text=f"{p:.1f}")
        self._upd_presets()

    def _sens(self,_=None):
        self._slbl.configure(text=f"{self.sat_var.get():.2f}")
        self._plbl.configure(text=f"{self.px_var.get():.1f}")
        self._upd_presets()

    def _upd_presets(self):
        s,p=round(self.sat_var.get(),2),round(self.px_var.get(),1)
        for name,(ps,pp) in SENS_PRESETS.items():
            match=round(ps,2)==s and round(pp,1)==p
            self._pbtn[name].configure(bg=C["btn_act"] if match else C["btn"])

    # ── Zoom / view ───────────────────────────────────────────────────────────

    def _zoom(self,k):
        self._zoom_key=k
        for k2,b in self._zbtn.items(): b.configure(bg=C["btn_act"] if k2==k else C["btn"])
        self.color_panel.set_zoom(k); self.bw_panel.set_zoom(k); self._rebuild()

    def _view_mode(self,m):
        self._view=m
        self._vg.configure(bg=C["btn_act"] if m=="grid" else C["btn"])
        self._vl.configure(bg=C["btn_act"] if m=="list" else C["btn"])
        self.color_panel.set_view(m); self.bw_panel.set_view(m); self._rebuild()

    # ── Recent ────────────────────────────────────────────────────────────────

    def _recent_menu(self):
        recent=[p for p in load_cfg().get("recent",[]) if os.path.exists(p)]
        m=tk.Menu(self,tearoff=0,bg=C["panel_bg"],fg=C["fg"],
                   activebackground=C["sel_bg"],activeforeground=C["fg"],font=FB,bd=0)
        if not recent: m.add_command(label="  (no recent files)",state="disabled")
        else:
            for path in recent:
                m.add_command(label=f"  {os.path.basename(path)}",command=lambda p=path:self.app.add_tab(p))
            m.add_separator(); m.add_command(label="  Clear recent",command=lambda:(save_cfg({**load_cfg(),"recent":[]})))
        try:
            wx=self.winfo_pointerx(); wy=self.winfo_pointery()
            btn=self.winfo_containing(wx,wy)
            m.tk_popup(btn.winfo_rootx(),btn.winfo_rooty()+btn.winfo_height())
        except: m.tk_popup(self.winfo_rootx()+180,self.winfo_rooty()+54)

    # ── Help ─────────────────────────────────────────────────────────────────

    def _settings(self): SettingsDialog(self, self.app)
    def _help(self): HelpDialog(self)

    # ── Cancel ───────────────────────────────────────────────────────────────

    def _cancel(self):
        self._stop.set(); self._cancel_btn.pack_forget()
        self.prog_v.set(0); self.prog_lbl.configure(text="")
        self._status("Analysis cancelled")

    # ── Open / analyze ────────────────────────────────────────────────────────

    def _open(self):
        path=filedialog.askopenfilename(title="Open PDF",filetypes=[("PDF","*.pdf")])
        if path: self.app.add_tab(path)
    
    def _open_file(self, path):
        """Open a specific PDF file (used for command-line args and 'Open with')"""
        if os.path.exists(path) and path.lower().endswith('.pdf'):
            self._load(path)
        else:
            messagebox.showerror("Invalid File", f"Cannot open file:\n{path}\n\nFile does not exist or is not a PDF.")

    def _load(self,path):
        self.pdf_path=path; self._status(f"Loading: {os.path.basename(path)}")
        self._stop.clear()
        self._cancel_btn.pack(side="right",padx=4,pady=14)
        threading.Thread(target=self._analyze,args=(path,),daemon=True).start()

    def _reanalyze(self):
        if not self.pdf_path: messagebox.showwarning("No PDF","Open a PDF first."); return
        self._stop.clear()
        self._cancel_btn.pack(side="right",padx=4,pady=14)
        threading.Thread(target=self._analyze,args=(self.pdf_path,),daemon=True).start()

    def _analyze(self,path):
        try:
            doc=fitz.open(path)
            if doc.is_encrypted: self._q.put(("need_pw",doc,path)); return
            self._run(doc)
        except Exception as ex: self._q.put(("error",str(ex)))

    def _run(self,doc):
        try:
            total=len(doc); cp=[]; bp=[]; data={}
            sat=self.sat_var.get(); px=self.px_var.get()/100
            quality=self.settings.get("detection_quality", 0.3)  # Use quality setting
            for i in range(total):
                if self._stop.is_set(): return
                page=doc[i]
                ic,pct,ink_cov=detect_color(page,sat=sat,px=px,quality=quality)
                rot=self.page_rots.get(i,0)
                thumb=make_thumb(page,rot=rot)
                data[i]={"pil":thumb,"is_color":ic,"pct":pct,"ink":ink_cov}
                (cp if ic else bp).append(i)
                self._q.put(("prog",int((i+1)/total*100),i+1,total))
            self._q.put(("done",doc,data,cp,bp))
        except Exception as ex: self._q.put(("error",str(ex)))

    # ── Queue ─────────────────────────────────────────────────────────────────

    def _poll(self):
        try:
            while True:
                item=self._q.get_nowait(); tag=item[0]
                if tag=="prog":
                    _,pct,cur,tot=item; self.prog_v.set(pct)
                    self.prog_lbl.configure(text=f"{cur}/{tot}")
                    self._status(f"Analyzing page {cur}/{tot}…")
                elif tag=="done":
                    _,doc,data,cp,bp=item; self._on_done(doc,data,cp,bp)
                elif tag=="need_pw":
                    _,doc,path=item; self._ask_pw(doc,path)
                elif tag=="done_print":
                    _,n=item; self.prog_v.set(0); self.prog_lbl.configure(text="")
                    self._status(f"✓ {n} print job(s) sent")
                    messagebox.showinfo("Print Sent",f"{n} job(s) dispatched.\nCheck printer queue.")
                elif tag=="print_prog":
                    _,lbl,cur,tot=item; self.prog_v.set(int(cur/max(tot,1)*100))
                    self.prog_lbl.configure(text=f"{lbl} {cur}/{tot}")
                elif tag=="error":
                    msg=item[1]; isp=len(item)>2 and item[2]=="print"
                    self._status("Error — see dialog"); self.prog_v.set(0); self.prog_lbl.configure(text="")
                    messagebox.showerror("Print Error" if isp else "Error", f"{'Print' if isp else 'Load'} failed:\n{msg}")
        except queue.Empty: pass
        self.after(100,self._poll)

    def _ask_pw(self,doc,path):
        pwd=simpledialog.askstring("Password Required",
            f"'{os.path.basename(path)}' is encrypted.\nEnter password:",show="*",parent=self)
        if pwd is None: self._status("Cancelled"); return
        if not doc.authenticate(pwd): messagebox.showerror("Wrong Password","Incorrect password."); return
        self._stop.clear()
        threading.Thread(target=self._run,args=(doc,),daemon=True).start()

    def _on_done(self,doc,data,cp,bp):
        self.doc=doc; self.color_pages=cp; self.bw_pages=bp; self.page_data=data
        self._undo.clear(); self._cancel_btn.pack_forget(); push_recent(self.pdf_path)
        self.app.notebook.tab(self, text=f"{os.path.basename(self.pdf_path)}   \u2715")
        for p in [self.color_panel,self.bw_panel]: p.set_zoom(self._zoom_key); p.set_view(self._view)
        self._rebuild()
        self.prog_v.set(100); self.prog_lbl.configure(text="Done")
        self._status(f"Loaded: {os.path.basename(self.pdf_path)}  |  {len(doc)} pages")
        self.after(2000,lambda:self.prog_v.set(0))
        self.after(2000,lambda:self.prog_lbl.configure(text=""))

    # ── Selection change ──────────────────────────────────────────────────────

    def on_sel_change(self,ptype):
        p=self.color_panel if ptype=="color" else self.bw_panel
        sel=p.get_sel_pages(); rng=ranges_str(sel) if sel else "none"
        self._status(f"{len(sel)} selected in {ptype.upper()}: {rng}  |  Del/M=move  Space=preview  Ctrl+R=rotate  F1=help")

    # ── Undo ─────────────────────────────────────────────────────────────────

    def _snap(self):
        self._undo.append({"color":list(self.color_pages),"bw":list(self.bw_pages),"rots":dict(self.page_rots)})
        if len(self._undo)>30: self._undo.pop(0)

    def _do_undo(self):
        if not self._undo: self._status("Nothing to undo"); return
        snap=self._undo.pop()
        self.color_pages=snap["color"]; self.bw_pages=snap["bw"]; self.page_rots=snap["rots"]
        if self.doc:
            for pn,d in self.page_data.items():
                d["pil"]=make_thumb(self.doc[pn],rot=self.page_rots.get(pn,0))
        self._rebuild(); self._status("Undo applied")

    # ── Rebuild ───────────────────────────────────────────────────────────────

    def _rebuild(self):
        self.color_pages=sorted(set(self.color_pages)); self.bw_pages=sorted(set(self.bw_pages))
        tot=len(self.page_data)
        cd=[(pn,self.page_data[pn]["pil"],True, self.page_data[pn]["pct"],self.page_rots.get(pn,0),self.page_data[pn].get("ink",0))
            for pn in self.color_pages if pn in self.page_data]
        bd=[(pn,self.page_data[pn]["pil"],False,self.page_data[pn]["pct"],self.page_rots.get(pn,0),self.page_data[pn].get("ink",0))
            for pn in self.bw_pages if pn in self.page_data]
        self.color_panel.populate(cd,total=tot); self.bw_panel.populate(bd,total=tot)
        self._upd_stats()

    # ── Move ──────────────────────────────────────────────────────────────────

    def move_pages(self,pnums,direction):
        self._snap()
        if direction=="color_to_bw":
            for p in pnums:
                if p in self.color_pages: self.color_pages.remove(p)
                if p not in self.bw_pages: self.bw_pages.append(p)
            self._rebuild(); self._status(f"Dragged {len(pnums)} page(s) → B/W")
        else:
            for p in pnums:
                if p in self.bw_pages: self.bw_pages.remove(p)
                if p not in self.color_pages: self.color_pages.append(p)
            self._rebuild(); self._status(f"Dragged {len(pnums)} page(s) → Color")

    def sel_to_bw(self):
        if not self.doc: return
        sel=self.color_panel.get_sel_pages()
        if not sel: self._status("Select colour pages first [A or Ctrl+Click]"); return
        self._snap()
        for p in sel:
            if p in self.color_pages: self.color_pages.remove(p)
            if p not in self.bw_pages: self.bw_pages.append(p)
        self._rebuild(); self._status(f"Moved {len(sel)} page(s) → B/W")

    def sel_to_color(self):
        if not self.doc: return
        sel=self.bw_panel.get_sel_pages()
        if not sel: self._status("Select B/W pages first [A or Ctrl+Click]"); return
        self._snap()
        for p in sel:
            if p in self.bw_pages: self.bw_pages.remove(p)
            if p not in self.color_pages: self.color_pages.append(p)
        self._rebuild(); self._status(f"Moved {len(sel)} page(s) → Color")

    def all_to_bw(self):
        if not self.doc: return
        self._snap(); self.bw_pages=sorted(self.color_pages+self.bw_pages); self.color_pages=[]; self._rebuild()

    def all_to_color(self):
        if not self.doc: return
        self._snap(); self.color_pages=sorted(self.color_pages+self.bw_pages); self.bw_pages=[]; self._rebuild()

    def _clear(self): self.color_panel.deselect_all(); self.bw_panel.deselect_all()
    def _jump(self):
        """Scroll both panels to a given page number."""
        if not self.doc: return
        pn_str = simpledialog.askstring("Jump to Page",
            f"Enter page number (1\u2013{len(self.doc)}):", parent=self)
        if not pn_str: return
        try: pn = int(pn_str.strip()) - 1
        except: self._status("Invalid page number"); return
        if not (0 <= pn < len(self.doc)):
            self._status(f"Page {pn+1} out of range"); return
        scrolled = False
        for panel in [self.color_panel, self.bw_panel]:
            for i, t in enumerate(panel.thumbs):
                if t.page_num == pn:
                    cols = ZOOM_LEVELS[panel.zoom_key][2] if panel.view_mode == "grid" else 1
                    row = i // cols
                    total_rows = max(1, -(-len(panel.thumbs) // cols))
                    frac = row / max(total_rows - 1, 1)
                    panel.canvas.yview_moveto(max(0, frac - 0.1))
                    panel._sel(t, False, False)
                    scrolled = True
                    break
        self._status(f"Jumped to page {pn+1}" if scrolled else f"Page {pn+1} not found in either panel")

    def _sort(self):
        if not self.doc: return
        self.color_pages=sorted(self.color_pages); self.bw_pages=sorted(self.bw_pages)
        self._rebuild(); self._status("Pages sorted")
    def _swap(self):
        if not self.doc: return
        self._snap(); self.color_pages,self.bw_pages=self.bw_pages,self.color_pages
        self._rebuild(); self._status("Panels swapped")

    # ── Rotate ────────────────────────────────────────────────────────────────

    def rotate_sel(self,deg,reset=False):
        if not self.doc: return
        sel=self.color_panel.get_sel_pages()+self.bw_panel.get_sel_pages()
        if not sel: self._status("Select pages to rotate first"); return
        self._snap()
        for pn in sel:
            self.page_rots[pn]=0 if reset else (self.page_rots.get(pn,0)+deg)%360
            self.page_data[pn]["pil"]=make_thumb(self.doc[pn],rot=self.page_rots[pn])
        self._rebuild(); self._status(f"Rotated {len(sel)} page(s)" + (" (reset)" if reset else f" {deg:+}°"))
    
    def _delete_selected(self):
        """Delete selected pages from both panels."""
        if not self.doc: return
        
        # Get selected pages from both panels
        color_sel = self.color_panel.get_sel_pages()
        bw_sel = self.bw_panel.get_sel_pages()
        all_sel = color_sel + bw_sel
        
        if not all_sel:
            self._status("Select pages to delete first")
            return
        
        # Confirm deletion
        n = len(all_sel)
        msg = f"Delete {n} page{'s' if n > 1 else ''}?\n\n"
        if color_sel:
            msg += f"• {len(color_sel)} from Color panel\n"
        if bw_sel:
            msg += f"• {len(bw_sel)} from B/W panel\n"
        msg += "\nThis cannot be undone (except via Undo)."
        
        if not messagebox.askyesno("Delete Pages", msg, icon='warning'):
            return
        
        # Take snapshot for undo
        self._snap()
        
        # Remove from color and bw page lists
        self.color_pages = [p for p in self.color_pages if p not in all_sel]
        self.bw_pages = [p for p in self.bw_pages if p not in all_sel]
        
        # Remove from page_data
        for pn in all_sel:
            if pn in self.page_data:
                del self.page_data[pn]
            if pn in self.page_rots:
                del self.page_rots[pn]
        
        # Rebuild display
        self._rebuild()
        self._status(f"Deleted {n} page{'s' if n > 1 else ''}")


    # ── Preview ───────────────────────────────────────────────────────────────

    def preview_page(self,pn):
        if self.doc: PagePreview(self,self.doc,pn,self.page_rots,app=self)

    # ── Save ─────────────────────────────────────────────────────────────────

    def _save_color(self): self._save_sub(self.color_pages,"color")
    def _save_bw(self):    self._save_sub(self.bw_pages,"bw")

    def _save_both(self):
        """Save color and B/W pages as two separate PDFs in one go."""
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        if not self.color_pages and not self.bw_pages:
            messagebox.showwarning("Empty","No pages to save."); return
        base = os.path.splitext(os.path.basename(self.pdf_path))[0]
        # Ask for a folder / base name via a save dialog (we append _color / _bw)
        out = filedialog.asksaveasfilename(
            title="Save Both — choose base filename (suffixes added automatically)",
            defaultextension=".pdf",
            initialfile=f"{base}.pdf",
            filetypes=[("PDF","*.pdf")])
        if not out: return
        stem = os.path.splitext(out)[0]
        saved = []
        errors = []
        for pages, label in [(self.color_pages,"color"),(self.bw_pages,"bw")]:
            if not pages: continue
            path = f"{stem}_{label}.pdf"
            try:
                nd = fitz.open()
                for pn in sorted(pages):
                    nd.insert_pdf(self.doc, from_page=pn, to_page=pn)
                    rot = self.page_rots.get(pn, 0)
                    if rot: nd[-1].set_rotation(rot)
                nd.save(path); nd.close()
                saved.append(f"{label.upper()} ({len(pages)}p) → {os.path.basename(path)}")
            except Exception as ex:
                errors.append(f"{label}: {ex}")
        if saved:
            self._status(f"Saved both: {len(saved)} file(s)")
            msg = "\n".join(saved)
            if errors: msg += "\n\nErrors:\n" + "\n".join(errors)
            messagebox.showinfo("Saved Both", msg)
        if errors and not saved:
            messagebox.showerror("Save Error", "\n".join(errors))

    def _save_sub(self,pnums,label):
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        if not pnums: messagebox.showwarning("Empty",f"No {label} pages to save."); return
        base=os.path.splitext(os.path.basename(self.pdf_path))[0]
        out=filedialog.asksaveasfilename(title=f"Save {label.upper()} pages",
            defaultextension=".pdf",initialfile=f"{base}_{label}.pdf",filetypes=[("PDF","*.pdf")])
        if not out: return
        try:
            nd=fitz.open()
            for pn in sorted(pnums):
                nd.insert_pdf(self.doc,from_page=pn,to_page=pn)
                rot=self.page_rots.get(pn,0)
                if rot: nd[-1].set_rotation(rot)
            nd.save(out); nd.close()
            self._status(f"Saved {len(pnums)} pages → {os.path.basename(out)}")
            messagebox.showinfo("Saved",f"Saved {len(pnums)} pages:\n{out}")
        except Exception as ex: messagebox.showerror("Save Error",str(ex))

    def _merge(self):
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        all_p=sorted(self.color_pages+self.bw_pages)
        if not all_p: messagebox.showwarning("Empty","No pages to merge."); return
        base=os.path.splitext(os.path.basename(self.pdf_path))[0]
        out=filedialog.asksaveasfilename(title="Save Merged PDF",
            defaultextension=".pdf",initialfile=f"{base}_merged.pdf",filetypes=[("PDF","*.pdf")])
        if not out: return
        try:
            nd=fitz.open()
            for pn in all_p:
                nd.insert_pdf(self.doc,from_page=pn,to_page=pn)
                rot=self.page_rots.get(pn,0)
                if rot: nd[-1].set_rotation(rot)
            nd.save(out); nd.close()
            self._status(f"Merged {len(all_p)} pages → {os.path.basename(out)}")
            messagebox.showinfo("Merged",f"Merged PDF ({len(all_p)} pages):\n{out}\n\nColor: {len(self.color_pages)}p  B/W: {len(self.bw_pages)}p")
        except Exception as ex: messagebox.showerror("Merge Error",str(ex))
    
    def _open_color_acrobat(self):
        """Open color pages in Acrobat"""
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        if not self.color_pages: messagebox.showwarning("Empty","No color pages to open."); return
        self._open_pages_in_acrobat(self.color_pages, "color")
    
    def _open_bw_acrobat(self):
        """Open B/W pages in Acrobat"""
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        if not self.bw_pages: messagebox.showwarning("Empty","No B/W pages to open."); return
        self._open_pages_in_acrobat(self.bw_pages, "bw")
    
    def _open_both_acrobat(self):
        """Open both color and B/W pages in separate Acrobat windows"""
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        if not self.color_pages and not self.bw_pages: 
            messagebox.showwarning("Empty","No pages to open."); return
        
        # Open color pages if available
        if self.color_pages:
            self._open_pages_in_acrobat(self.color_pages, "color")
        
        # Open B/W pages if available
        if self.bw_pages:
            # Small delay to ensure both windows open properly
            import time
            time.sleep(0.3)
            self._open_pages_in_acrobat(self.bw_pages, "bw")
        
        msg = []
        if self.color_pages: msg.append(f"Color: {len(self.color_pages)} pages")
        if self.bw_pages: msg.append(f"B/W: {len(self.bw_pages)} pages")
        self._status(f"Opened in Acrobat — {', '.join(msg)}")
    
    def _open_pages_in_acrobat(self, pnums, label):
        """Create temp PDF and open in Acrobat"""
        try:
            nd = fitz.open()
            for pn in sorted(pnums):
                nd.insert_pdf(self.doc, from_page=pn, to_page=pn)
                rot = self.page_rots.get(pn, 0)
                if rot: nd[-1].set_rotation(rot)

            # Create descriptive temp file name based on original PDF name
            base = os.path.splitext(os.path.basename(self.pdf_path))[0][:100]
            display_label = "color" if label == "color" else "black"
            
            # Use the descriptive name as a prefix to ensure uniqueness and clarity in Acrobat
            fd, tmp_path = tempfile.mkstemp(prefix=f"{base}_{display_label}_", suffix=".pdf")
            os.close(fd)

            nd.save(tmp_path)
            nd.close()
            # Open in default PDF viewer (Acrobat)
            if platform.system() == "Windows":
                os.startfile(tmp_path)
            elif platform.system() == "Darwin":  # macOS
                subprocess.run(["open", tmp_path])
            else:  # Linux
                subprocess.run(["xdg-open", tmp_path])
            self._status(f"Opened {len(pnums)} {label.upper()} pages in Acrobat")
        except Exception as ex:
            messagebox.showerror("Open Error", str(ex))

    # ── Print ─────────────────────────────────────────────────────────────────

    def _print_both(self):
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        self._print_dlg("both")
    def _print_color(self):
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        self._print_dlg("color")
    def _print_bw(self):
        if not self.doc: messagebox.showwarning("No PDF","Open a PDF first."); return
        self._print_dlg("bw")

    def _print_dlg(self,mode):
        dlg=PrintDialog(self,self,mode=mode); self.wait_window(dlg)
        if dlg.result:
            threading.Thread(target=self._print_worker,args=(dlg.result,mode),daemon=True).start()

    def _print_worker(self,settings,mode):
        tmp=[]
        try:
            jobs=[]
            if mode in("both","color") and self.color_pages: jobs.append(("color",self.color_pages,settings["color_printer"]))
            if mode in("both","bw") and self.bw_pages:       jobs.append(("bw",self.bw_pages,settings["bw_printer"]))
            if not jobs: self._q.put(("error","No pages to print.","print")); return
            for idx, (jt,pages,printer) in enumerate(jobs):
                self._q.put(("print_prog",jt.upper(),0,len(pages)))
                result = self._render_pdf(pages,settings,jt)
                if result:
                    tmp_f, scale_pct = result
                    tmp.append(tmp_f)
                    self._send(tmp_f,printer,settings,scale_pct,jt)
                    # Add delay between print jobs to prevent conflicts
                    if idx < len(jobs) - 1:
                        import time
                        time.sleep(2)
            self._q.put(("done_print",len(jobs)))
            cleanup_delay = self.settings.get("cleanup_delay", 45)
            def _clean():
                import time; time.sleep(cleanup_delay)  # Use configurable cleanup delay
                for f in tmp:
                    try: os.unlink(f)
                    except: pass
            threading.Thread(target=_clean,daemon=True).start()
        except Exception as ex:
            for f in tmp:
                try: os.unlink(f)
                except: pass
            self._q.put(("error",str(ex),"print"))

    def _render_pdf(self,pnums,settings,jtype):
        nd=fitz.open(); paper=settings["paper"]
        if paper=="Custom...":
            try: pw,ph=float(settings["custom_w"] or 8.5),float(settings["custom_h"] or 11.0)
            except: pw,ph=8.5,11.0
        else: pw,ph=PAPER_SIZES.get(paper,(8.5,11.0)) or (8.5,11.0)
        paw,pah=pw*72,ph*72; orient=settings["orientation"]; sm=settings["scale"]
        try: zp=float(settings.get("zoom_pct","100"))/100
        except: zp=1.0
        gray=settings.get("grayscale_bw",False) and jtype=="bw"
        scales=[]  # Track scale percentages
        for pn in sorted(pnums):
            src=self.doc[pn]; sr=src.rect; rot=self.page_rots.get(pn,0)
            if orient=="Landscape" or (orient=="Auto" and sr.width>sr.height): dw,dh=max(paw,pah),min(paw,pah)
            else: dw,dh=min(paw,pah),max(paw,pah)
            np2=nd.new_page(width=dw,height=dh)
            if sm=="Actual Size (100%)": sc=1.0
            elif sm=="Fit to Page":      sc=min(dw/sr.width,dh/sr.height)
            elif sm=="Shrink to Fit":    sc=min(1.0,min(dw/sr.width,dh/sr.height))
            elif sm=="Fill Page (Crop)": sc=max(dw/sr.width,dh/sr.height)
            elif sm=="Custom %...":      sc=zp
            else:                        sc=min(dw/sr.width,dh/sr.height)
            scales.append(sc*100)  # Store scale as percentage
            sw,sh=sr.width*sc,sr.height*sc; x0,y0=(dw-sw)/2,(dh-sh)/2
            np2.show_pdf_page(fitz.Rect(x0,y0,x0+sw,y0+sh),self.doc,pn,rotate=rot)
            if gray:
                # Use configurable print DPI
                dpi = self.settings.get("print_dpi", 300)
                scale_factor = dpi / 72
                pix=np2.get_pixmap(matrix=fitz.Matrix(scale_factor, scale_factor),colorspace=fitz.csGRAY)
                np2.insert_image(np2.rect,stream=pix.tobytes())
        fd,tmp=tempfile.mkstemp(suffix=".pdf"); os.close(fd); nd.save(tmp); nd.close()
        # Calculate average scale for status message
        avg_scale = sum(scales)/len(scales) if scales else 100
        return tmp, avg_scale

    def _send(self,pdf,printer,settings,scale_pct=100,jtype=""):
        copies=settings.get("copies",1); sp=platform.system()
        if sp=="Windows":
            win32print, win32api = _lazy_import_win32()
            if win32api:
                try:
                    # Add quotes around printer name only if it contains spaces
                    printer_param = f'"{printer}"' if ' ' in printer else printer
                    for _ in range(copies): 
                        result = win32api.ShellExecute(0, "printto", pdf, printer_param, ".", 0)
                        if result <= 32:  # ShellExecute returns <= 32 on error
                            raise Exception(f"ShellExecute failed with code {result}")
                except Exception as e:
                    self._q.put(("error", f"Print failed for {printer}: {str(e)}", "print"))
                    return
            else:
                try: os.startfile(pdf,"print")
                except: subprocess.Popen(["rundll32.exe","msprint.dll,PrintDocumentOnPrinter",pdf,printer])
        else: subprocess.run(["lpr","-P",printer,"-#",str(copies),pdf],check=False,timeout=30)
        # Show scale info if "Fit" mode
        scale_info = f" @{scale_pct:.0f}%" if settings.get("scale") in ["Fit to Page", "Shrink to Fit"] else ""
        self._status(f"✓ Sent {jtype.upper()} → {printer}{scale_info}")


class App(_TkinterDnD.Tk if HAS_DND else tk.Tk):
    def __init__(self):
        super().__init__()
        self.title("PDF Color Splitter & Smart Printer  v4")
        self.configure(bg=C["bg"]); self.geometry("1440x920"); self.minsize(1160,720)
        
        cfg = load_cfg()
        self.settings = cfg.get("settings", DEFAULT_SETTINGS.copy())
        
        # Tabbed interface container
        style = ttk.Style()
        style.configure("TNotebook", background=C["bg"])
        self.notebook = ttk.Notebook(self)
        self.notebook.pack(fill="both", expand=True)
        
        # Tab closing logic
        self.notebook.bind("<Button-1>", self._on_tab_click)
        self.notebook.bind("<Button-3>", self._on_tab_right_click)
        self.bind("<Control-w>", lambda e: self.close_tab(self.notebook.index("current")))
        
        self._setup_global_dnd()
        
        # Start with one empty tab if no args
        if len(sys.argv) <= 1:
            self.add_tab()

    def add_tab(self, path=None):
        ws = PDFWorkspace(self.notebook, self, path)
        title = f"{os.path.basename(path)}   \u2715" if path else "New Tab   \u2715"
        self.notebook.add(ws, text=title)
        self.notebook.select(ws)
        return ws

    def _setup_global_dnd(self):
        if HAS_DND:
            self.drop_target_register(DND_FILES)
            self.dnd_bind("<<Drop>>", self._on_global_drop)

    def _on_global_drop(self, e):
        paths = self._parse_drop_data(e.data)
        for p in paths:
            if p.lower().endswith(".pdf") and os.path.isfile(p):
                self.add_tab(p)

    def _open_file(self, path):
        """Handles external file opens (CLI/Explorer) by creating a new tab."""
        if os.path.exists(path) and path.lower().endswith('.pdf'):
            self.add_tab(path)

    @staticmethod
    def _parse_drop_data(data):
        """Parse the path string returned by tkinterdnd2."""
        import re
        data = data.strip()
        # Extract paths inside braces (handles spaces in filenames)
        braced = re.findall(r'\{([^}]+)\}', data)
        if braced:
            return braced
        # No braces — single path
        if data:
            return [data]
        return []

    def close_tab(self, index):
        """Closes a tab with a confirmation dialog and cleans up resources."""
        try:
            title = self.notebook.tab(index, "text")
            if messagebox.askyesno("Close Tab", f"Are you sure you want to close '{title}'?\nAny unsaved changes will be lost."):
                # Get the workspace widget to stop its threads and close its document
                ws = self.notebook.nametowidget(self.notebook.tabs()[index])
                if hasattr(ws, '_stop'): ws._stop.set()
                if hasattr(ws, 'doc') and ws.doc: ws.doc.close()
                
                self.notebook.forget(index)
                
                # If no tabs left, open a new blank one
                if not self.notebook.tabs():
                    self.add_tab()
        except Exception:
            pass

    def _on_tab_click(self, e):
        """Detects if the click was on the 'X' portion of the tab."""
        # Ensure the click is actually on a tab element
        element = self.notebook.identify(e.x, e.y)
        if not element:
            return None
        
        try:
            index = self.notebook.index(f"@{e.x},{e.y}")
            if index >= 0:
                # Find the right edge of this tab by scanning to the right
                right_edge = e.x
                limit = self.notebook.winfo_width()
                step = 8
                while right_edge < limit:
                    try:
                        curr_index = self.notebook.index(f"@{right_edge+step},{e.y}")
                        if curr_index == index:
                            right_edge += step
                        else:
                            break
                    except Exception:
                        break
                while right_edge < limit:
                    try:
                        curr_index = self.notebook.index(f"@{right_edge+1},{e.y}")
                        if curr_index == index:
                            right_edge += 1
                        else:
                            break
                    except Exception:
                        break
                
                # If the click is in the right-most 16 pixels of the tab
                if e.x > (right_edge - 16):
                    self.close_tab(index)
                    return "break" # Prevent the notebook from selecting the tab if it's closing
        except Exception:
            pass
        return None

    def _on_tab_right_click(self, e):
        idx = self.notebook.index(f"@{e.x},{e.y}")
        if idx >= 0:
            m = tk.Menu(self, tearoff=0)
            m.add_command(label="Close Tab", command=lambda: self.close_tab(idx))
            m.tk_popup(e.x_root, e.y_root)
            
    def on_close(self):
        """Show confirmation dialog before exiting the application."""
        if not messagebox.askyesno("Exit", "Are you sure you want to exit?\nAll open PDF tabs will be closed."):
            return

        # Stop background tasks and close docs in all tabs
        for tab_id in self.notebook.tabs():
            ws = self.notebook.nametowidget(tab_id)
            if hasattr(ws, '_stop'): ws._stop.set()
            if hasattr(ws, 'doc') and ws.doc: 
                try: ws.doc.close()
                except: pass
        
        cfg = load_cfg()
        cfg["settings"] = self.settings
        save_cfg(cfg)
        self.destroy()


# ══════════════════════════════════════════════════════════════════════════════

def main():
    app = App()
    app.protocol("WM_DELETE_WINDOW", app.on_close)
    
    # Handle "Open with" - check for PDF file passed as command-line argument
    if len(sys.argv) > 1:
        # Join all arguments in case the path has spaces and wasn't properly quoted
        pdf_path = ' '.join(sys.argv[1:])
        
        # Remove quotes if Windows added them
        pdf_path = pdf_path.strip('"').strip("'")
        
        # Convert to absolute path in case it's relative
        if not os.path.isabs(pdf_path):
            pdf_path = os.path.abspath(pdf_path)
        
        # Verify it's a valid PDF file
        if os.path.exists(pdf_path) and pdf_path.lower().endswith('.pdf'):
            # Schedule the file to open after the UI is fully initialized
            # Increased delay to ensure UI is ready
            app.after(200, lambda: app._open_file(pdf_path))
        else:
            # If file doesn't exist, show error after UI loads
            app.after(300, lambda: messagebox.showerror(
                "File Not Found", 
                f"Cannot open file:\n{pdf_path}\n\nFile does not exist or is not a PDF."
            ))
    
    app.mainloop()

if __name__=="__main__":
    main()
