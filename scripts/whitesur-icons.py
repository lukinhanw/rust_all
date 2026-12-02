"""Picks the WhiteSur icons WinRust uses (assets\icons\whitesur) and writes a render list (out.png=in.svg) for an SVG renderer
such as resvg at 128 px. Usage: whitesur-icons.py <WhiteSur src folder> <out folder> <list file>. Follows git symlink stubs."""
import os, sys

SRC = sys.argv[1]  # WhiteSur-icon-theme\src
OUT = sys.argv[2]  # assets\icons\whitesur

FOLDERS = {
    "folder": ["folder"], "documents": ["folder-documents"], "downloads": ["folder-download"], "music": ["folder-music"],
    "pictures": ["folder-images", "folder-pictures"], "videos": ["folder-videos"], "desktop": ["user-desktop"], "home": ["user-home"],
    "trash": ["user-trash"], "trash-full": ["user-trash-full"],
}
T = lambda *n: list(n)
TYPES = {
    "txt": T("text-x-generic", "text-plain"), "log": T("text-x-log", "text-x-generic"), "ini": T("text-x-generic"), "cfg": T("text-x-generic"), "conf": T("text-x-generic"),
    "md": T("text-markdown", "text-x-markdown", "text-x-generic"), "pdf": T("application-pdf"),
    "zip": T("application-zip", "application-x-zip", "package-x-generic"), "7z": T("application-x-7z-compressed", "package-x-generic"),
    "rar": T("application-x-rar", "package-x-generic"), "tar": T("application-x-tar", "package-x-generic"), "gz": T("application-x-gzip", "package-x-generic"),
    "xz": T("application-x-xz", "package-x-generic"),
    "exe": T("application-vnd.microsoft.portable-executable", "application-x-ms-dos-executable", "application-x-executable"),
    "msi": T("application-x-msi", "application-x-ms-dos-executable", "application-x-executable"),
    "bat": T("application-x-shellscript", "text-x-script"), "cmd": T("application-x-shellscript", "text-x-script"), "ps1": T("application-x-shellscript", "text-x-script"),
    "sh": T("application-x-shellscript", "text-x-script"),
    "png": T("image-png", "image-x-generic"), "jpg": T("application-image-jpg", "image-jpeg", "image-x-generic"), "jpeg": T("application-image-jpg", "image-jpeg", "image-x-generic"),
    "gif": T("application-image-gif", "image-gif", "image-x-generic"), "bmp": T("application-image-bmp", "image-bmp", "image-x-generic"), "ico": T("application-image-ico", "image-x-generic"),
    "webp": T("image-webp", "image-x-generic"), "svg": T("image-svg+xml", "image-x-generic"), "tif": T("application-image-tiff", "image-x-generic"), "tiff": T("application-image-tiff", "image-x-generic"),
    "psd": T("application-photoshop", "image-x-generic"),
    "mp3": T("audio-mpeg", "audio-x-mp3", "audio-x-generic"), "wav": T("audio-x-wav", "audio-x-generic"), "flac": T("audio-x-flac", "audio-x-generic"),
    "ogg": T("audio-x-vorbis+ogg", "application-ogg", "audio-x-generic"), "m4a": T("audio-mp4", "audio-x-generic"),
    "mp4": T("video-mp4", "video-x-generic"), "mkv": T("video-x-matroska", "video-x-generic"), "avi": T("video-x-msvideo", "video-x-generic"),
    "mov": T("video-quicktime", "video-x-generic"), "webm": T("video-webm", "video-x-generic"),
    "html": T("text-html"), "htm": T("text-html"), "css": T("text-css"), "js": T("application-javascript", "text-javascript", "text-x-script"),
    "ts": T("text-typescript", "application-typescript", "text-x-script"), "json": T("application-json"), "xml": T("text-xml", "application-xml", "text-x-generic"),
    "py": T("text-x-python"), "rs": T("text-rust", "text-x-rust", "text-x-script"), "c": T("text-x-csrc", "text-x-c"), "h": T("text-x-chdr", "text-x-csrc"),
    "cpp": T("text-x-c++src", "text-x-csrc"), "java": T("text-x-java"), "go": T("text-x-go", "text-x-script"), "toml": T("application-toml", "text-x-generic"),
    "sql": T("application-sql"), "csv": T("text-csv", "x-office-spreadsheet"),
    "doc": T("x-office-document"), "docx": T("x-office-document"), "odt": T("x-office-document"), "rtf": T("x-office-document"),
    "xls": T("x-office-spreadsheet"), "xlsx": T("x-office-spreadsheet"), "ods": T("x-office-spreadsheet"),
    "ppt": T("x-office-presentation"), "pptx": T("x-office-presentation"), "odp": T("x-office-presentation"),
    "iso": T("application-x-cd-image", "application-vnd.efi.iso"), "ttf": T("font-x-generic"), "otf": T("font-x-generic"),
    "torrent": T("application-torrent"), "apk": T("application-apk", "android-package-archive"), "epub": T("application-epub+zip"),
}
APPS = {
    "code": "visual-studio-code", "opera": "opera", "discord": "discord", "chrome": "google-chrome", "msedge": "microsoft-edge", "firefox": "firefox",
    "brave": "brave", "claude": "claude", "obs64": "obs", "steam": "steam", "telegram": "telegram", "whatsapp": "whatsapp", "vlc": "vlc",
    "notepad": "accessories-text-editor", "windowsterminal": "terminal", "wt": "terminal", "rust-explorer": "file-manager", "explorer": "file-manager",
    "task manager": "utilities-system-monitor", "taskmgr": "utilities-system-monitor", "rust-settings": "preferences-system", "systemsettings": "preferences-system",
    "gimp": "gimp", "blender": "blender", "figma": "figma", "notion": "notion", "obsidian": "obsidian", "postman": "postman", "dropbox": "dropbox",
    "audacity": "audacity", "krita": "krita", "inkscape": "inkscape", "filezilla": "filezilla", "zoom": "Zoom", "githubdesktop": "github-desktop",
    "studio64": "android-studio", "kodi": "kodi", "mpv": "mpv", "soffice": "libreoffice", "slack": "slack", "signal": "signal-desktop",
    "thunderbird": "thunderbird", "qbittorrent": "qbittorrent", "sublime_text": "sublime-text", "pycharm64": "pycharm", "webstorm64": "webstorm",
    "rider64": "rider", "idea64": "idea", "zed": "zed", "antigravity": "antigravity", "anydesk": "anydesk", "battle.net": "battlenet", "peazip": "PeaZip",
    "winword": "ms-word", "excel": "ms-excel", "powerpnt": "ms-powerpoint", "outlook": "ms-outlook", "olk": "ms-outlook", "onenote": "ms-onenote",
    "calculatorapp": "calc", "gitkraken": "gitkraken", "clion64": "clion", "goland64": "goland", "datagrip64": "datagrip", "codex": "codex-desktop",
    "docker desktop": "docker", "minecraftlauncher": "minecraft", "heroic": "heroic", "git-bash": "git",
}

def resolve(path, depth=0):
    """A real SVG, following git's symlink stubs (checked out as small text files holding the target)."""
    if not os.path.isfile(path) or depth > 5:
        return None
    with open(path, "rb") as f:
        head = f.read(300)
    if head.lstrip().startswith(b"<"):
        return path
    target = head.decode("utf-8", "ignore").strip()
    return resolve(os.path.normpath(os.path.join(os.path.dirname(path), target)), depth + 1)

def find(group, names):
    for n in names:
        for g in group:
            p = resolve(os.path.join(SRC, g, "scalable", n + ".svg"))
            if p:
                return p
    return None

lines, missing = [], []
for kind, table, groups in [("folders", FOLDERS, ["places"]), ("types", TYPES, ["mimes"]), ("apps", {k: [v] for k, v in APPS.items()}, ["apps"])]:
    for key, names in table.items():
        p = find(groups, names)
        if p:
            lines.append(f"{os.path.join(OUT, kind, key + '.png')}={p}")
        else:
            missing.append(f"{kind}/{key}")
open(sys.argv[3], "w", encoding="utf-8").write("\n".join(lines) + "\n")
print(len(lines), "icons;", "missing:", ", ".join(missing) or "none")
