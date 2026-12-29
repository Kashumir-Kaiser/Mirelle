/* Read-only observer for scripts/qa/support.py on a disposable Wine desktop.
 * Inspect only the live reader's own diagnostics and confirmation controls.
 * No clipboard, window hooks, test mode in Mirelle or screen capture. */
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static WCHAR preview[98305];
static int detail = -1;
static const char *notice = "none";

static BOOL query(HWND h, UINT msg, WPARAM size, LPARAM data, DWORD_PTR *result) {
    return SendMessageTimeoutW(h, msg, size, data,
                               SMTO_ABORTIFHUNG | SMTO_BLOCK, 1500, result) != 0;
}

static BOOL CALLBACK inspect(HWND h, LPARAM arg) {
    int id = GetDlgCtrlID(h);
    WCHAR cls[32], text[512];
    DWORD_PTR n;
    DWORD pid;
    if (!IsWindowVisible(h) || !GetWindowThreadProcessId(h, &pid)
        || pid != (DWORD)arg || !GetClassNameW(h, cls, 32)) return TRUE;
    /* Numbers are the stable control IDs in crates/desktop/src/panel.rs. */
    if (id == 148 && !lstrcmpiW(cls, L"BUTTON")) {
        if (query(h, BM_GETCHECK, 0, 0, &n)) detail = (int)n;
    } else if (id == 149 && !lstrcmpiW(cls, L"EDIT")) {
        if (!query(h, WM_GETTEXT, ARRAYSIZE(preview), (LPARAM)preview, &n)
            || n >= ARRAYSIZE(preview) - 1) preview[0] = 0;
    } else if (!id && !lstrcmpiW(cls, L"STATIC")
               && query(h, WM_GETTEXT, ARRAYSIZE(text), (LPARAM)text, &n) && n > 0) {
        if (!wcscmp(text, L"Session diagnostics cleared.")) notice = "cleared";
        if (!wcscmp(text, L"Diagnostics saved.")) notice = "saved";
        if (!wcscmp(text, L"Local storage is unavailable. Try again.")) notice = "unavailable";
        if (wcsstr(text, L"Export failed.") == text) {
            const WCHAR *reason = text + wcslen(L"Export failed.");
            static BOOL noted;
            notice = "failed";
            if (!wcscmp(reason, L" This system cannot check file streams. Use a local NTFS drive on Windows 11."))
                notice = "streams";
            if (!noted) {
                noted = TRUE;
                /* Match fixed public strings. Don't print arbitrary UI text. */
                const char *code = !wcscmp(reason, L" Access denied or file unavailable. Check permissions or choose another location.") ? "ACCESS" :
                    !wcscmp(reason, L" This folder changed or isn\x2019t available. Choose another folder.") ? "DEST_CHANGED" :
                    !wcscmp(reason, L" Choose a valid new name with the expected extension.") ? "BAD_NAME" :
                    !wcscmp(reason, L" Choose a regular file on a local NTFS drive. Make a local copy first.") ? "NOT_LOCAL" :
                    !wcscmp(reason, L" Choose a local NTFS folder on the same drive as your profile.") ? "DEST_VOLUME" :
                    !wcscmp(reason, L" This name is already in use. Choose a new name.") ? "NAME_TAKEN" :
                    !wcscmp(reason, L" Free some space and try again. Leave at least 256 MiB free.") ? "NO_SPACE" :
                    !wcscmp(reason, L" I couldn\x2019t verify the result. No copy was saved.") ? "INVALID_OUTPUT" :
                    !wcscmp(reason, L" Couldn\x2019t start a protected worker. Repair the installation and try again.") ? "ISOLATION" :
                    !strcmp(notice, "streams") ? "STREAM_CHECK" : "UNKNOWN";
                fprintf(stderr, "Export refused with %s\n", code);
                fflush(stderr);
            }
        }
    }
    return TRUE;
}

static int observe(void) {
    WCHAR title[80];
    HWND reader, paper;
    DWORD pid = 0, owner = 0, tid;
    GUITHREADINFO info = {0};
    preview[0] = 0;
    detail = -1;
    notice = "none";
    reader = FindWindowW(L"Mirelle.Archivist.v1", NULL);
    paper = FindWindowW(L"Mirelle.Paper.v1", NULL);
    if (!reader || !paper || !(tid = GetWindowThreadProcessId(reader, &pid))
        || !GetWindowThreadProcessId(paper, &owner) || !pid || pid != owner) return 3;
    info.cbSize = sizeof info;
    if (!GetGUIThreadInfo(tid, &info)) return 4;
    HWND save = FindWindowW(L"#32770", L"Choose a new name");
    if (save && IsWindowVisible(save) && GetWindowThreadProcessId(save, &owner) && owner == pid) {
        GUITHREADINFO modal = {0};
        modal.cbSize = sizeof modal;
        if (!GetGUIThreadInfo(GetWindowThreadProcessId(save, NULL), &modal)) return 4;
        WCHAR name[256] = {0};
        DWORD_PTR count = 0;
        if (!IsWindowEnabled(save) || modal.hwndActive != save || !IsChild(save, modal.hwndFocus)
            || !query(modal.hwndFocus, WM_GETTEXT, ARRAYSIZE(name), (LPARAM)name, &count)) {
            puts("opening");
        } else if (!wcscmp(name, L"C:\\QA-private-4189\\review.jsonl")) {
            puts("destination");
        } else {
            puts(!wcscmp(name, L"Mirelle-diagnostics.jsonl") ? "picker" : "wrong-field");
        }
        return 0;
    }
    if (info.flags & GUI_INMENUMODE) {
        puts("menu");
        return 0;
    }
    if (!IsWindowVisible(paper)) {
        puts("hidden");
        return 0;
    }
    if (!GetWindowTextW(paper, title, ARRAYSIZE(title))) return 5;
    int focus = info.hwndFocus && IsChild(paper, info.hwndFocus) ? GetDlgCtrlID(info.hwndFocus) : 0;
    if (!wcscmp(title, L"Mirelle \x00b7 Clear diagnostics?")) {
        printf("confirm %d\n", focus);
        return 0;
    }
    if (wcscmp(title, L"Mirelle \x00b7 Diagnostics")) {
        puts("other");
        return 0;
    }
    EnumChildWindows(paper, inspect, (LPARAM)pid);
    HWND front = GetForegroundWindow();
    if (front && front != paper && front != reader && front != GetDesktopWindow()) {
        char cls[96] = {0};
        static HWND recorded;
        if (front != recorded) {
            recorded = front;
            GetClassNameA(front, cls, sizeof cls);
            GetWindowThreadProcessId(front, &owner);
            fprintf(stderr, "Other foreground class %s visible=%d enabled=%d same-app=%d observer=%d\n",
                    cls, !!IsWindowVisible(front), !!IsWindowEnabled(front),
                    owner == pid, owner == GetCurrentProcessId());
            fflush(stderr);
        }
    }
    printf("log %d %d %s %s %s %s %s\t", focus, detail, notice,
           IsWindowEnabled(paper) ? "enabled" : "disabled",
           info.hwndActive == paper ? "active" : "inactive",
           !front ? "no-foreground" : front == paper ? "front" : front == reader ? "reader" :
           front == GetDesktopWindow() ? "desktop" : "external",
           !info.hwndFocus ? "none" : info.hwndFocus == paper ? "paper" : "other");
    for (int i = 0; preview[i]; ++i) {
        if (preview[i] > 127) return 6;
        if (preview[i] != L'\r') printf("%02x", (unsigned)preview[i]);
    }
    putchar('\n');
    return 0;
}

int main(void) {
    WCHAR guard[4];
    GetDesktopWindow(); /* Initialize the Wine display driver. */
    if (GetEnvironmentVariableW(L"MIRELLE_DISPOSABLE_DESKTOP", guard, 4) != 1
        || guard[0] != L'1' || !GetModuleHandleW(L"winex11.drv")) return 2;
    /* One observer for the entire experiment. Starting a process between
       keypresses and focus checks can itself change window activation. */
    int command;
    while ((command = getchar()) != EOF) {
        if (command != '?') return 7;
        int result = observe();
        if (result != 0) return result;
        if (fflush(stdout) != 0) return 8;
    }
    return 0;
}
