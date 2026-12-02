--!strict
-- The user's VELIS tasks (`velis-core docs/api/external-projects.md` §2, the tasks module's
-- `/api/tasks`): a list filtered by status, a task opened in place, and the status transitions
-- the server allows (open → in_progress → done; confirmed / cancelled / postponed for the author
-- and administrators). Every call is `Velis:RequestAsync` to the API as the signed-in user.

local ui = require("@vcode/ui")

local tasks = {}

export type Task = {
    id: number,
    title: string,
    description: string?,
    status: string?,
    priority: string?,
    due_date: string?,
    creator: string?,
    creator_name: string?,
    assignee: string?,
    assignee_name: string?,
    is_assigned: boolean?,
    is_closed: boolean?,
    kind: string?,
    project_id: number?,
    source: string?,
    postponed_until: string?,
    created_at: string?,
}

export type Filter = "all" | "open" | "in_progress" | "done" | "closed"

export type Board = {
    items: () -> { Task },
    filter: () -> Filter,
    setFilter: (f: Filter) -> (),
    selected: () -> number?,
    select: (id: number?) -> (),
    query: () -> string,
    setQuery: (q: string) -> (),
    refresh: (() -> ())?,
    transition: (task: Task, status: string) -> (),
    loading: () -> boolean,
    dialog: (v: View, I18n: any) -> UiNode,
}

local STATUSES = { "all", "open", "in_progress", "done", "closed" }

local TITLE = { size = 13, weight = "medium" :: FontWeight, lineHeight = 16, color = "text-chrome" :: Color }
local BODY = { size = 12, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-muted" :: Color }
local DIM = { size = 11, weight = "regular" :: FontWeight, lineHeight = 14, color = "text-muted" :: Color }
local SELECTED = { w = "full", gap = 6, px = 12, py = 10, radius = 6, fill = "surface-2" :: Color }
local CARD = { w = "full", gap = 6, px = 12, py = 10, radius = 6, fill = "surface-1" :: Color }

local function statusOf(task: Task): string
    if task.is_closed == true then
        return "closed"
    end
    return task.status or "open"
end

local function matches(task: Task, filter: Filter, query: string): boolean
    if filter ~= "all" and statusOf(task) ~= filter then
        return false
    end
    if query ~= "" then
        local q = string.lower(query)
        local hay = string.lower((task.title or "") .. " " .. (task.description or ""))
        if string.find(hay, q, 1, true) == nil then
            return false
        end
    end
    return true
end

function tasks.create(ctx: any, Velis: any, rev: any): Board
    local list: { Task } = {}
    local filter: Filter = "open"
    local selected: number? = nil
    local query = ctx:CreateEditor("")
    local busy = false
    local changed = rev

    query.Changed:Connect(function(text)
        changed:Fire()
    end)

    local function ready(): boolean
        return Velis:State().phase == "ready"
    end

    local function detail(v: View, I18n: any, task: Task): UiNode
        local card: { UiNode } = {
            ui.text(task.title or "", TITLE),
            ui.text(I18n:T("tasks.meta", {
                status = I18n:T(`tasks.status.{statusOf(task)}`),
                priority = task.priority or "normal",
                assignee = task.assignee_name or task.assignee or "—",
                due = task.due_date or "—",
            }), DIM),
        }
        if task.description ~= nil and task.description ~= "" then
            table.insert(card, ui.text(task.description, BODY))
        end
        local buttons: { UiNode } = {}
        local status = statusOf(task)
        local function transition(to: string, label: string)
            table.insert(buttons, ui.button({ key = `velis-task-{task.id}-{to}`, text = label, variant = "neutral", size = "small", disabled = busy, onPress = v:Handler(function()
                board.transition(task, to)
            end) }))
        end
        if status == "open" then
            transition("in_progress", I18n:T("tasks.action.start"))
            transition("done", I18n:T("tasks.action.done"))
        elseif status == "in_progress" then
            transition("done", I18n:T("tasks.action.done"))
        elseif status == "done" then
            transition("confirmed", I18n:T("tasks.action.confirm"))
        end
        if status ~= "closed" and (task.is_assigned == false or task.creator == Velis:State().username) then
            transition("cancelled", I18n:T("tasks.action.cancel"))
        end
        if #buttons > 0 then
            table.insert(card, ui.row({ gap = 6, wrap = true }, buttons))
        end
        return ui.col({ key = `velis-task-detail-{task.id}` }, { ui.col(CARD, card) })
    end

    local board: Board = {} :: any

    function board.items(): { Task }
        return list
    end
    function board.filter(): Filter
        return filter
    end
    function board.setFilter(f: Filter)
        filter = f
        changed:Fire()
    end
    function board.selected(): number?
        return selected
    end
    function board.select(id: number?)
        selected = id
        changed:Fire()
    end
    function board.query(): string
        return query:Text()
    end
    function board.setQuery(q: string)
        query:SetText(q)
    end
    function board.loading(): boolean
        return busy
    end
    function board.refresh()
        if not ready() or busy then
            return
        end
        busy = true
        changed:Fire()
        task.spawn(function()
            local r = Velis:RequestAsync("GET", "/api/tasks")
            busy = false
            if r.ok and type(r.json) == "table" then
                local raw = if type(r.json.tasks) == "table" then r.json.tasks else r.json
                list = {}
                for _, t in raw do
                    if type(t) == "table" and type(t.id) == "number" then
                        table.insert(list, t)
                    end
                end
            end
            changed:Fire()
        end)
    end
    function board.transition(task: Task, status: string)
        if busy then
            return
        end
        busy = true
        changed:Fire()
        task.spawn(function()
            local r = Velis:RequestAsync("POST", `/api/tasks/{task.id}/status`, { status = status })
            busy = false
            if not r.ok and type(r.error) == "string" then
                error(r.error, 0)
            end
            board.refresh()
        end)
    end

    function board.dialog(v: View, I18n: any): UiNode
        local rows: { UiNode } = {}
        local shown = 0
        for _, t in list do
            byId[t.id] = t
            if matches(t, filter, query:Text()) then
                shown += 1
                local isOpen = selected == t.id
                local status = statusOf(t)
                local line: { UiNode } = {
                    ui.text((if t.is_assigned == false then "" else "▸ ") .. (t.title or ""), { size = 13, weight = if isOpen then "medium" :: FontWeight else "regular" :: FontWeight, lineHeight = 16, wrap = true, color = if status == "closed" then "text-muted" :: Color else "text-chrome" :: Color }),
                    ui.text(I18n:T(`tasks.status.{status}`) .. " · " .. (t.assignee_name or t.assignee or "") .. (if t.due_date ~= nil then " · " .. t.due_date else ""), DIM),
                }
                -- The row is a pressable box laid out as the card: pressing it opens or closes the task.
                table.insert(rows, ui.box({ key = `velis-task-row-{t.id}`, w = "full", onPress = v:Handler(function()
                    board.select(if isOpen then nil else t.id)
                end), hover = "surface-2" }, { ui.col({ w = "full" }, { ui.col(if isOpen then SELECTED else CARD, line) }) }))
                if isOpen then
                    table.insert(rows, detail(v, I18n, t))
                end
            end
        end
        local function pill(f: Filter): UiNode
            return ui.button({ key = `velis-tasks-filter-{f}`, text = I18n:T(`tasks.status.{f}`), variant = if filter == f then "primary" else "neutral", size = "small", onPress = v:Handler(function()
                board.setFilter(f)
            end) })
        end
        local filters: { UiNode } = {}
        for _, f in STATUSES do
            table.insert(filters, pill(f))
        end
        if #rows == 0 then
            table.insert(rows, ui.text(I18n:T(if busy then "tasks.loading" else "tasks.empty"), BODY))
        end
        return ui.col({ key = "velis-tasks", w = "full" }, {
            ui.dialogHeader({ title = I18n:T("tasks.title"), description = I18n:T("tasks.description", { count = tostring(shown) }) }),
            ui.col({ key = "velis-tasks-body", w = "full", px = 16, pt = 12, pb = 16, gap = 12 }, {
                ui.row({ key = "velis-tasks-filters", w = "full", gap = 6, wrap = true }, filters),
                ui.row({ key = "velis-tasks-tools", w = "full", gap = 8 }, {
                    ui.col({ w = "full" }, { ui.field({ key = "velis-tasks-query", editor = query, placeholder = I18n:T("tasks.search"), size = "small", clearable = true }) }),
                    ui.button({ key = "velis-tasks-refresh", text = I18n:T("tasks.refresh"), variant = "neutral", size = "small", loading = busy, onPress = v:Handler(function()
                        board.refresh()
                    end) }),
                }),
                ui.col({ key = "velis-tasks-list", w = "full", gap = 6, maxH = 520, scrollY = true }, rows),
            }),
        })
    end

    return board
end

return tasks