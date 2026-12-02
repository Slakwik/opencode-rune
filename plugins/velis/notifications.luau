--!strict
-- The VELIS notification feed (`docs/api/external-projects.md` §3): a titlebar pill with the unread
-- count while signed in, polled every 30 s (the server asks for no faster), and a dialog listing
-- the latest with their actions. The host owns the session (`Velis` service); every call here is
-- `Velis:RequestAsync` to the API as the signed-in user.

local ui = require("@vcode/ui")

local notifications = {}

export type Item = {
    id: number,
    source: string?,
    kind: string?,
    title: string,
    body: string?,
    link: string?,
    severity: string?,
    actions: { { id: string, label: string? } }?,
    createdAt: string?,
    readAt: string?,
    resolution: string?,
}

local POLL_SECONDS = 30
local PAGE = 30

local TITLE = { size = 13, weight = "medium" :: FontWeight, lineHeight = 16, color = "text-chrome" :: Color }
local BODY = { size = 12, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-muted" :: Color }
local DIM = { size = 11, weight = "regular" :: FontWeight, lineHeight = 14, color = "text-muted" :: Color }
local CARD = { w = "full", gap = 6, px = 12, py = 10, radius = 6, fill = "surface-1" :: Color }

export type Feed = {
    unread: () -> number,
    items: () -> { Item },
    refresh: ((done: (() -> ())?) -> ())?,
    markAllRead: () -> (),
    act: (item: Item, actionId: string) -> (),
    openLink: (item: Item) -> (),
    dialog: (v: View, I18n: any) -> UiNode,
}

function notifications.create(ctx: any, Velis: any, System: any, Dialog: any): Feed
    local unreadCount = 0
    local list: { Item } = {}
    local changed = ctx:CreateSignal()
    local timer: thread? = nil

    local function ready(): boolean
        return Velis:State().phase == "ready"
    end

    local server = function(): string
        return Velis:State().server or ""
    end

    local function schedule()
        if timer ~= nil and timer ~= coroutine.running() and coroutine.status(timer) == "suspended" then
            task.cancel(timer)
        end
        timer = task.delay(POLL_SECONDS, function()
            timer = nil
            feed.refresh()
        end)
    end

    local function applyCount()
        local c = Velis:RequestAsync("GET", "/api/notifications/count")
        if c.ok and type(c.json) == "table" then
            unreadCount = tonumber(c.json.unread) or 0
        end
    end

    local function applyList()
        local r = Velis:RequestAsync("GET", `/api/notifications?status=all&limit={PAGE}`)
        if r.ok and type(r.json) == "table" and type(r.json.items) == "table" then
            list = r.json.items
        end
        changed:Fire()
    end

    local feed: Feed = {} :: any

    function feed.unread(): number
        return unreadCount
    end

    function feed.items(): { Item }
        return list
    end

    function feed.refresh(done: (() -> ())?)
        if not ready() then
            return
        end
        task.spawn(function()
            applyCount()
            applyList()
            schedule()
            if done ~= nil then
                done()
            end
        end)
    end

    function feed.markAllRead()
        task.spawn(function()
            Velis:RequestAsync("POST", "/api/notifications/read", { all = true })
            feed.refresh()
        end)
    end

    function feed.act(item: Item, actionId: string)
        task.spawn(function()
            local r = Velis:RequestAsync("POST", `/api/notifications/{item.id}/actions/{actionId}`)
            if not r.ok and type(r.error) == "string" then
                error(r.error, 0)
            end
            feed.refresh()
        end)
    end

    function feed.openLink(item: Item)
        local href = item.link
        if href ~= nil then
            -- `/open/<module>/<kind>/<id>`: the server's page opens the object in the client.
            System:OpenExternal(server() .. href)
        end
    end

    function feed.dialog(v: View, I18n: any): UiNode
        local rows: { UiNode } = {}
        for _, item in list do
            local card: { UiNode } = {
                ui.text(item.title or "", { size = 13, weight = if item.readAt == nil then "medium" :: FontWeight else "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-chrome" :: Color }),
            }
            if item.body ~= nil and item.body ~= "" then
                table.insert(card, ui.text(item.body, BODY))
            end
            local meta: { UiNode } = {}
            if item.source ~= nil and item.source ~= "" then
                table.insert(meta, ui.text(item.source, DIM))
            end
            if item.createdAt ~= nil then
                table.insert(meta, ui.text(tostring(item.createdAt), DIM))
            end
            if #meta > 0 then
                table.insert(card, ui.row({ gap = 8, wrap = true }, meta))
            end
            local buttons: { UiNode } = {}
            if item.link ~= nil then
                table.insert(buttons, ui.button({ key = `velis-notif-open-{item.id}`, text = I18n:T("notifications.open"), variant = "neutral", size = "small", onPress = v:Handler(function()
                    feed.openLink(item)
                end) }))
            end
            for _, action in item.actions or {} do
                table.insert(buttons, ui.button({ key = `velis-notif-action-{item.id}-{action.id}`, text = action.label or action.id, variant = "neutral", size = "small", onPress = v:Handler(function()
                    feed.act(item, action.id)
                end) }))
            end
            if #buttons > 0 then
                table.insert(card, ui.row({ gap = 6, wrap = true }, buttons))
            end
            table.insert(rows, ui.col({ key = `velis-notif-{item.id}` }, { ui.col(CARD, card) }))
        end
        if #rows == 0 then
            table.insert(rows, ui.text(I18n:T("notifications.empty"), BODY))
        end
        local header: { UiNode } = {
            ui.row({ key = "velis-notifications-actions", w = "full", gap = 8, justify = "end" }, {
                ui.button({ key = "velis-notifications-read-all", text = I18n:T("notifications.markAllRead"), variant = "neutral", size = "small", disabled = unreadCount == 0, onPress = v:Handler(function()
                    feed.markAllRead()
                end) }),
                ui.button({ key = "velis-notifications-refresh", text = I18n:T("notifications.refresh"), variant = "neutral", size = "small", onPress = v:Handler(function()
                    feed.refresh()
                end) }),
            }),
        }
        return ui.col({ key = "velis-notifications", w = "full" }, {
            ui.dialogHeader({ title = I18n:T("notifications.title"), description = I18n:T("notifications.description") }),
            ui.col({ key = "velis-notifications-body", w = "full", px = 16, pt = 12, pb = 16, gap = 12, maxH = 480, scrollY = true }, { ui.col({ w = "full", gap = 4 }, header), ui.col({ w = "full", gap = 8 }, rows) }),
        })
    end

    -- `feed` is referenced by `schedule` before the methods exist; it is a table, so that is fine.
    return feed
end

return notifications