# 键盘焦点

照 Radix（shadcn 底下那层）的行为做：用键盘能走到每个控件、看得见焦点在哪、弹出层接住焦点再还回来。代码在 `src/design/focus.rs`（共用机制）、`src/design/menu.rs`（菜单的键盘）、`src/regions.rs`（窗口分区）。

## 焦点环（`:focus-visible`）

- 最近一次输入是按键时，有焦点的控件显示焦点环；鼠标一按就藏起来（`focus::root` 在窗口根上记）。GPUI 自带的 `last_input_was_keyboard` 鼠标一动就变，浏览器的 `:focus-visible` 要等点击，所以自己记。
- 外观：控件外面 3pt 的 `ring/50` 空心圆角框（`focus::ring`），描边控件的边同时换成 `ring`。GPUI 的扩散阴影会把透明底控件整块涂灰，所以画成叠在上面的一圈。
- 鼠标点按钮不把焦点拿走（macOS 和 Safari 的做法）：正在写的文档点顶栏按钮，光标还在原处。键盘用 Tab 走到按钮上，↩ 或空格点它（GPUI 自带的键盘点击，松键时触发）。

## Tab 顺序

- 窗口根（`focus::root`）接住没人用的 Tab / ⇧Tab，按绘制顺序走：侧栏、顶栏、正文。编辑器自己用 Tab（缩进），表格用 Tab 在单元格之间走，带 `tab_events` 的输入框自己处理；这些地方的 Tab 不会被拿走。
- 进 Tab 顺序的：`Button`（不含禁用的）、`TextField`、编辑器本身、`focus::focusable` 包起来的可点区域（设置页的开关 `settings::switch`、确认框的「不再提示」、组件库的复选框和开关）、`Segment`。键盘菜单里的行只用方向键走，不在 Tab 顺序里。
- 只负责画的控件（`Switch`、`Checkbox`、`Radio`）由调用方接点击的那一层拿焦点：用 `focus::focusable(div().id(…)…, 圆角)` 包起来，↩ / 空格就是点它，焦点环画在这一层外面。

## 一组一个停靠点（`focus::Roving`）

- Radix 的 roving focus（`RadioGroup`、`ToggleGroup`、`Tabs`）：整组只占一个 Tab 停靠点，Tab 进来落在选中的那个（没有选中的就第一个；组里有焦点时就是那个），← → ↑ ↓ 在组内移动（跳过禁用的，到头绕回），Home / End 到首尾。
- `.picks()`：方向键落到哪个就选哪个（Tabs、RadioGroup 的自动激活）；不加时只移动焦点，↩ / 空格才选（ToggleGroup）。
- 成员是组里的 `Segment` 和 `Focusable`（`.picked(选中)`、`.disabled(…)`、`.on_click(…)`：方向键选中时调用的就是这个点击）。
- `Segmented::named(id)` 自动套一层 `Roving::picks`（`Segmented::of` 已带）；没命名的 Segmented 每段各是一个停靠点。已接入：设置页的分段选择、版本历史的「全部 / 已命名」、组件库。

## 对话框（focus trap）

- `Dialog::keys(&DialogFocus, …)`：对话框打开时把焦点拿过来，画出来以后交给标了 `autofocus` 的控件，没有就给第一个控件（Radix Dialog）；关上时还给原来的地方（期间别处拿走了就不还）。Tab / ⇧Tab 只在框里循环（`focus::trap`，用 vendor 补丁 0093 的 `Window::tab_stops`）。
- 确认框（`Confirm`）：危险操作（删除等）焦点先落在「取消」（Radix AlertDialog），其他落在动作按钮上（`Button::autofocus`）。规则是 `focus::on_button`：焦点在按钮上时 ↩ 归那个按钮，不归对话框的默认动作；焦点不在按钮上时 ↩ 照 design-lane 的规定，危险操作是取消。

## 菜单（`Popover::keyboard`）

- 用键盘打开（触发按钮上按 ↩ / 空格）：焦点落在第一行；用鼠标打开：焦点在菜单上，按 ↓ 到第一行。正文或输入框有光标时，鼠标打开的菜单不抢焦点（编辑器里的按键照旧）。
- ↑ ↓ Home End 在可用的行之间走（跳过禁用行，到头绕回）；字母跳到下一个以它开头的行（1 秒内连着打算前缀）；↩ / 空格点当前行；Tab 不动。
- 子菜单：→ 打开（行要给 `MenuItem::opens`），焦点落在子菜单第一行；← 或 Esc 关子菜单、焦点回到那一行。
- Esc 关菜单（`keyboard` 的参数），焦点回到打开它的按钮。菜单是直接不画了，焦点掉在空处时窗口的 `on_focus_lost` 调 `focus::restore`，按记下的来处还回去。
- 鼠标按下就打开的触发按钮（行的「…」、显示、自动删除），再加 `on_click(focus::keyboard_click(…))` 接 ↩ / 空格。只在悬停时出现的按钮（行的「…」「+」）拿到键盘焦点时也显示出来。
- 已接入：文档「…」及页宽、下载子菜单，侧栏行菜单及下载子菜单、批量菜单、顶层文件夹和文件夹行菜单，面包屑「…」，回收站的行菜单和自动删除，文件夹页的显示菜单，编辑/阅读模式菜单。窗口的 Esc（`close_list_menus`）在键盘菜单持有焦点时让给菜单自己（`design::menu_has_focus`）。
- 斜杠菜单、@ 提及这类边打字边选的菜单不用它，焦点留在编辑器里，各自的 ↑ ↓ ↩ 照旧。

## 窗口分区（`regions.rs`）

- F6 / ⇧F6：侧栏 → 顶栏（文档页才有）→ 正文 → 侧栏，落在该区第一个控件上；正文是文档时回到原来的光标。专注模式只剩正文。快捷键在设置里可以改（「焦点移到下一个 / 上一个区域」）。
- 侧栏或顶栏里按 Esc（没别的东西用它时）：回到文档的光标。
- 编辑器里只拿走 F6，Esc、Tab、Vim 的按键都还是编辑器的。
