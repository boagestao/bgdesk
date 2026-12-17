#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <tchar.h>
#include <uni_links_desktop/uni_links_desktop_plugin.h>
#include <windows.h>

#include <algorithm>
#include <cwchar>
#include <iostream>
#include <string>

#include "flutter_window.h"
#include "utils.h"
#include "service_control.h"

typedef char** (*FUNC_RUSTDESK_CORE_MAIN)(int*);
typedef void (*FUNC_RUSTDESK_FREE_ARGS)( char**, int);
typedef int (*FUNC_RUSTDESK_GET_APP_NAME)(wchar_t*, int);
typedef int (*FUNC_RUSTDESK_IS_DISABLE_INSTALLATION)();
typedef int (*FUNC_RUSTDESK_IS_INCOMING_ONLY)();
/// Note: `--server`, `--service` are already handled in [core_main.rs].
const std::vector<std::string> parameters_white_list = {"--install", "--cm"};

const wchar_t* getWindowClassName();

static std::wstring GetProcessExecutableName(DWORD pid) {
  HANDLE process = ::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
  if (!process) {
    return L"";
  }
  std::wstring path(32 * 1024, L'\0');
  DWORD size = static_cast<DWORD>(path.size());
  const BOOL ok = ::QueryFullProcessImageNameW(process, 0, path.data(), &size);
  ::CloseHandle(process);
  if (!ok) {
    return L"";
  }
  path.resize(size);
  const size_t separator = path.find_last_of(L"\\/");
  return separator == std::wstring::npos ? path : path.substr(separator + 1);
}

// Other programs can own a window with the app's title: Windows 11 Explorer
// keeps hidden, cloaked TabProxyWindows titled after app tabs, such as a
// browser tab. Only a window of this executable is an existing instance.
static HWND FindAppWindow(const wchar_t* class_name, const wchar_t* title) {
  const std::wstring exe_name = GetProcessExecutableName(::GetCurrentProcessId());
  if (exe_name.empty()) {
    return NULL;
  }
  HWND hwnd = NULL;
  while ((hwnd = ::FindWindowExW(NULL, hwnd, class_name, title)) != NULL) {
    DWORD pid = 0;
    ::GetWindowThreadProcessId(hwnd, &pid);
    if (_wcsicmp(GetProcessExecutableName(pid).c_str(), exe_name.c_str()) == 0) {
      return hwnd;
    }
  }
  return NULL;
}

// Flutter 3.47 made Impeller the default renderer on Windows. It needs a GPU
// and driver that can run it and has no software fallback, so old computers got
// a blank white window. Skia works on them and falls back to software.
template <typename Project>
static auto UseSkiaRenderer(Project& project, int)
    -> decltype(project.set_impeller_switch(project.impeller_switch())) {
  using ImpellerSwitch = decltype(project.impeller_switch());
  project.set_impeller_switch(ImpellerSwitch::Disabled);
}

// Older Flutter versions have no such switch and already use Skia.
template <typename Project>
static void UseSkiaRenderer(Project&, long) {}

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command)
{
  if (auto result = service_control::HandleCommand(command_line)) {
    return static_cast<int>(*result);
  }
  HINSTANCE hInstance = LoadLibraryA("libbgdesk.dll");
  if (!hInstance)
  {
    std::cout << "Failed to load libbgdesk.dll." << std::endl;
    return EXIT_FAILURE;
  }
  FUNC_RUSTDESK_CORE_MAIN rustdesk_core_main =
      (FUNC_RUSTDESK_CORE_MAIN)GetProcAddress(hInstance, "rustdesk_core_main_args");
  if (!rustdesk_core_main)
  {
    std::cout << "Failed to get rustdesk_core_main." << std::endl;
    return EXIT_FAILURE;
  }
  FUNC_RUSTDESK_FREE_ARGS free_c_args =
      (FUNC_RUSTDESK_FREE_ARGS)GetProcAddress(hInstance, "free_c_args");
  if (!free_c_args)
  {
    std::cout << "Failed to get free_c_args." << std::endl;
    return EXIT_FAILURE;
  }
  std::vector<std::string> command_line_arguments =
      GetCommandLineArguments();
  // Remove possible trailing whitespace from command line arguments
  for (auto& argument : command_line_arguments) {
    argument.erase(argument.find_last_not_of(" \n\r\t"));
  }

  int args_len = 0;
  char** c_args = rustdesk_core_main(&args_len);
  if (!c_args)
  {
    std::string args_str = "";
    for (const auto& argument : command_line_arguments) {
      args_str += (argument + " ");
    }
    // std::cout << "BGDesk [" << args_str << "], core returns false, exiting without launching Flutter app." << std::endl;
    return EXIT_SUCCESS;
  }
  std::vector<std::string> rust_args(c_args, c_args + args_len);
  free_c_args(c_args, args_len);
  FUNC_RUSTDESK_IS_DISABLE_INSTALLATION rustdesk_is_disable_installation =
      (FUNC_RUSTDESK_IS_DISABLE_INSTALLATION)GetProcAddress(hInstance, "rustdesk_is_disable_installation");
  bool is_disable_installation =
      rustdesk_is_disable_installation && rustdesk_is_disable_installation() != 0;
  const auto installParam = std::string("--install");
  // Flutter reads the original process command line, not only rust_args, so
  // remove the `--install` injected by the portable wrapper here as well. This
  // also lets `no-install.exe` continue as a portable app when installation is
  // disabled. See: https://github.com/rustdesk/rustdesk-server-pro/issues/991#issuecomment-4978376890
  if (is_disable_installation) {
    command_line_arguments.erase(
        std::remove(command_line_arguments.begin(),
                    command_line_arguments.end(),
                    installParam),
        command_line_arguments.end());
  }

  std::wstring app_name = L"BGDesk";
  FUNC_RUSTDESK_GET_APP_NAME get_rustdesk_app_name = (FUNC_RUSTDESK_GET_APP_NAME)GetProcAddress(hInstance, "get_rustdesk_app_name");
  if (get_rustdesk_app_name) {
    wchar_t app_name_buffer[512] = {0};
    if (get_rustdesk_app_name(app_name_buffer, 512) == 0) {
      app_name = std::wstring(app_name_buffer);
    }
  }

  // Uri links dispatch
  HWND hwnd = FindAppWindow(getWindowClassName(), app_name.c_str());
  if (hwnd == NULL) {
    hwnd = FindAppWindow(nullptr, app_name.c_str());
  }
  if (hwnd != NULL) {
    // Allow multiple flutter instances when being executed by parameters
    // contained in whitelists.
    bool allow_multiple_instances = false;
    for (auto& whitelist_param : parameters_white_list) {
      allow_multiple_instances =
          allow_multiple_instances ||
          std::find(command_line_arguments.begin(),
                    command_line_arguments.end(),
                    whitelist_param) != command_line_arguments.end();
    }
    if (!allow_multiple_instances) {
      // The process launched by the user owns the foreground permission.
      // Transfer it to the existing instance before restoring/focusing.
      DWORD pid = 0;
      ::GetWindowThreadProcessId(hwnd, &pid);
      if (pid != 0) {
        ::AllowSetForegroundWindow(pid);
      }
      if (::IsIconic(hwnd)) {
        ::ShowWindow(hwnd, SW_RESTORE);
      } else {
        ::ShowWindow(hwnd, SW_SHOW);
      }
      ::BringWindowToTop(hwnd);
      ::SetForegroundWindow(hwnd);
      if (!command_line_arguments.empty()) {
        DispatchToUniLinksDesktop(hwnd);
      }
      return EXIT_FAILURE;
    }
  }

  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent())
  {
    CreateAndAttachConsole();
  }

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");
  // The cliente edition runs on unknown, possibly very old computers. The suporte
  // edition keeps Flutter's default renderer.
  FUNC_RUSTDESK_IS_INCOMING_ONLY rustdesk_is_incoming_only =
      (FUNC_RUSTDESK_IS_INCOMING_ONLY)GetProcAddress(hInstance, "rustdesk_is_incoming_only");
  if (!rustdesk_is_incoming_only || rustdesk_is_incoming_only() != 0) {
    UseSkiaRenderer(project, 0);
  }
  // connection manager hide icon from taskbar
  bool is_cm_page = false;
  auto cmParam = std::string("--cm");
  if (!command_line_arguments.empty() && command_line_arguments.front().compare(0, cmParam.size(), cmParam.c_str()) == 0) {
    is_cm_page = true;
  }
  bool is_install_page = false;
  if (!command_line_arguments.empty() && command_line_arguments.front().compare(0, installParam.size(), installParam.c_str()) == 0) {
    is_install_page = true;
  }

  command_line_arguments.insert(command_line_arguments.end(), rust_args.begin(), rust_args.end());
  project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

  FlutterWindow window(project);
  Win32Window::Point origin(10, 10);
  Win32Window::Size size(800, 600);
  std::wstring window_title;
  if (is_cm_page) {
    window_title = app_name + L" - Connection Manager";
  } else if (is_install_page) {
    window_title = app_name + L" - Install";
  } else {
    window_title = app_name;
  }
  if (!window.CreateAndShow(window_title, origin, size, !is_cm_page)) {
      return EXIT_FAILURE;
  }
  window.SetQuitOnClose(true);

  ::MSG msg;
  while (::GetMessage(&msg, nullptr, 0, 0))
  {
    ::TranslateMessage(&msg);
    ::DispatchMessage(&msg);
  }

  ::CoUninitialize();
  return EXIT_SUCCESS;
}
