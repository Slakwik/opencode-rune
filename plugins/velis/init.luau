--!strict
-- The VELIS session (`plugins/velis`): the dialog that sets the server and signs in, the session
-- in the profile's settings, and signing out. The host owns the token, the cookie and their
-- renewal (`Velis` service, `features/velis` over `vcode-velis-client`); this plugin draws and asks.

local plugin = require("@vcode/plugin")
local ui = require("@vcode/ui")
local skills = require("@self/skills")
local notifications = require("@self/notifications")
local tasks = require("@self/tasks")

local LABEL = { size = 13, weight = "medium" :: FontWeight, lineHeight = 16, color = "text-chrome" :: Color }
local ERROR = { key = "velis-error", size = 11, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-danger" :: Color }
local NOTE = { size = 12, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-muted" :: Color }

return plugin.defineWindow(function(ctx)
    local I18n = ctx:GetService("I18n")
    local Dialog = ctx:GetService("Dialog")
    local Toast = ctx:GetService("Toast")
    local System = ctx:GetService("System")
    local Sessions = ctx:GetService("Sessions")
    local Server = ctx:GetService("Server")
    local App = ctx:GetService("App")
    local Velis = ctx:GetService("Velis")

    local server = ctx:CreateEditor("")
    local username = ctx:CreateEditor("")
    local password = ctx:CreateEditor("")
    local rev = ctx:CreateSignal()
    local formError: string? = nil
    local tools = skills.create(ctx, Velis)
    local feed = notifications.create(ctx, Velis, System, Dialog)
    local board = tasks.create(ctx, Velis, rev)
    local synced: { [string]: boolean } = {}
    -- What the last model sync wrote: the OpenCode server's \`velis\` provider.
    local provider: VelisResponse? = nil
    local lastPhase: VelisPhase? = nil

    -- Ready: the models into the OpenCode server's config, the skills as the agent's tools.
    local function onReady()
        task.spawn(function()
            provider = Velis:SyncProviderAsync()
            rev:Fire()
        end)
        tools.refresh(function()
            rev:Fire()
        end)
        feed.refresh(function()
            App:SetBadge(if feed.unread() > 0 then feed.unread() else nil)
        end)
        -- The server's telemetry hears that this client signed in (one event; nothing else is sent).
        Velis:RequestAsync("POST", "/api/client-bridge/telemetry", { events = { { event = "velis.signed_in", source = "vcode", props = {} } } })
    end

    -- The dialog as the VELIS history keeps it (`PUT /api/client-bridge/conversations/{id}`): every
    -- user and assistant turn with the message's own id, once per dialog until it changes.
    local function syncHistory()
        local session = Sessions:Routed()
        if session == nil or Velis:State().phase ~= "ready" then
            return
        end
        task.spawn(function()
            local res = Server:RequestAsync("GET", `/api/session/{Server:EncodeUri(session.id)}/message?limit=500&order=asc`)
            local messages: { { clientMessageId: string, role: string, content: string } } = {}
            if res.ok and type(res.json) == "table" then
                for _, m in res.json do
                    if type(m) == "table" and (m.role == "user" or m.role == "assistant") and type(m.id) == "string" then
                        local parts: { string } = {}
                        for _, part in m.parts or {} do
                            if type(part) == "table" and part.type == "text" and type(part.text) == "string" then
                                table.insert(parts, part.text)
                            end
                        end
                        local content = table.concat(parts, "\n")
                        if content ~= "" then
                            table.insert(messages, { clientMessageId = m.id, role = m.role, content = content })
                        end
                    end
                end
            end
            local r = Velis:RequestAsync("PUT", `/api/client-bridge/conversations/{Server:EncodeUri(session.id)}`, { title = session.title, workspace = session.directory, messages = messages })
            if r.ok then
                synced[session.id] = true
                Toast:Success(I18n:T("sync.done"), I18n:T("sync.doneDescription", { count = tostring(#messages) }))
            elseif type(r.error) == "string" then
                Toast:Error(I18n:T("sync.failed"), r.error)
            end
        end)
    end

    Velis.StateChanged:Connect(function()
        local phase = Velis:State().phase
        if phase == "ready" and lastPhase ~= "ready" then
            onReady()
        elseif phase ~= "ready" and lastPhase == "ready" then
            tools.withdraw()
            provider = nil
        end
        lastPhase = phase
        rev:Fire()
    end)

    -- The kept session, read back once the window is up.
    task.spawn(function()
        local st = Velis:RestoreAsync()
        if st.phase == "ready" and lastPhase ~= "ready" then
            lastPhase = "ready"
            onReady()
        end
    end)

    local function version(): string
        return `{rev:Version()}|{server:Version()}|{username:Version()}|{password:Version()}`
    end

    local function label(text: string): UiNode
        return ui.text(text, LABEL)
    end

    local function open()
        local s = Velis:State()
        if server:Text() == "" then
            server:SetText(s.server or "https://velis.itbg.ru")
        end
        formError = nil
        Dialog:Open("velis")
    end

    local function signIn()
        local s = Velis:State()
        if s.busy then
            return
        end
        formError = nil
        local target = server:Text()
        rev:Fire()
        task.spawn(function()
            if target ~= (s.server or "") then
                local set = Velis:SetServerAsync(target)
                if set.error ~= nil and set.phase ~= "ready" then
                    formError = set.error
                    rev:Fire()
                    return
                end
            end
            local st = Velis:LoginAsync(username:Text(), password:Text())
            password:SetText("")
            if st.phase == "ready" then
                if lastPhase ~= "ready" then
                    lastPhase = "ready"
                    onReady()
                end
                Dialog:Close()
                Toast:Success(I18n:T("signedIn.title"), I18n:T("signedIn.description", { name = st.displayName or st.username or "" }))
            else
                formError = st.error or I18n:T("error.signIn")
            end
            rev:Fire()
        end)
    end

    local function signOut()
        task.spawn(function()
            Velis:LogoutAsync()
            rev:Fire()
        end)
    end

    local function dialog(v: View): UiNode
        local s = Velis:State()
        local busy = s.busy
        local body: { UiNode } = {
            ui.col({ key = "velis-server", w = "full", gap = 8 }, {
                label(I18n:T("field.server")),
                ui.field({ key = "velis-server-field", editor = server, placeholder = "https://velis.itbg.ru", size = "large", disabled = busy, invalid = formError ~= nil }),
            }),
            ui.col({ key = "velis-username", w = "full", gap = 8 }, {
                label(I18n:T("field.username")),
                ui.field({ key = "velis-username-field", editor = username, placeholder = I18n:T("field.usernamePlaceholder"), size = "large", disabled = busy }),
            }),
            ui.col({ key = "velis-password", w = "full", gap = 8 }, {
                label(I18n:T("field.password")),
                ui.field({ key = "velis-password-field", editor = password, placeholder = I18n:T("field.passwordPlaceholder"), size = "large", secure = true, disabled = busy, onSubmit = v:Handler(function()
                    signIn()
                end) }),
            }),
        }
        if formError ~= nil then
            table.insert(body, ui.text(formError :: string, ERROR))
        end
        table.insert(body, ui.text(I18n:T("note.keepSecret"), NOTE))
        table.insert(body, ui.row({ key = "velis-actions", w = "full", gap = 8, justify = "end" }, {
            ui.button({ key = "velis-cancel", text = I18n:T("action.cancel"), variant = "neutral", disabled = busy, onPress = v:Handler(function()
                Dialog:Close()
            end) }),
            ui.button({ key = "velis-sign-in", text = I18n:T("action.signIn"), variant = "primary", loading = busy, disabled = busy or username:Text() == "" or password:Text() == "", onPress = v:Handler(function()
                signIn()
            end) }),
        }))
        return ui.col({ key = "velis-dialog", w = "full" }, {
            ui.dialogHeader({ title = I18n:T("dialog.title"), description = I18n:T("dialog.description") }),
            ui.col({ key = "velis-dialog-body", w = "full", px = 16, pt = 16, pb = 16, gap = 16 }, body),
        })
    end

    local function sessionRow(v: View): UiNode
        local s = Velis:State()
        local who = if s.phase == "ready" then (s.displayName or s.username or "") :: string else "" :: string
        local description = if s.phase == "ready"
            then I18n:T("session.signedInAs", { name = who, server = s.server or "" })
            elseif s.phase == "ended"
            then I18n:T("session.ended", { reason = s.error or "" })
            else I18n:T("session.signedOut")
        local control = if s.phase == "ready"
            then ui.button({ key = "velis-sign-out", text = I18n:T("action.signOut"), variant = "neutral", disabled = s.busy, onPress = v:Handler(function()
                signOut()
            end) })
            else ui.button({ key = "velis-sign-in", text = I18n:T("action.signIn"), variant = "neutral", disabled = s.busy, onPress = v:Handler(function()
                open()
            end) })
        return ui.settingsRow({ id = "velis-session", title = I18n:T("session.title"), description = description }, control)
    end

    local function modelsRow(v: View): UiNode?
        local s = Velis:State()
        if s.phase ~= "ready" then
            return nil
        end
        local p = provider
        local description = if p == nil
            then I18n:T("models.syncing")
            elseif p.ok and type(p.json) == "table"
            then I18n:T("models.synced", { count = tostring((p.json :: any).models), config = tostring((p.json :: any).config) })
            else I18n:T("models.failed", { reason = p.error or tostring(p.status) })
        return ui.settingsRow(
            { id = "velis-models", title = I18n:T("models.title"), description = description },
            ui.button({ key = "velis-models-resync", text = I18n:T("models.resync"), variant = "neutral", disabled = s.busy, onPress = v:Handler(function()
                onReady()
            end) })
        )
    end

    local function skillsRow(v: View): UiNode
        local n = tools.count()
        return ui.settingsRow(
            { id = "velis-skills", title = I18n:T("skills.title"), description = I18n:T(if n > 0 then "skills.count" else "skills.none", { count = tostring(n) }) },
            ui.button({ key = "velis-skills-refresh", text = I18n:T("skills.refresh"), variant = "neutral", disabled = Velis:State().phase ~= "ready", onPress = v:Handler(function()
                tools.refresh(function()
                    rev:Fire()
                end)
            end) })
        )
    end

    ctx:AddCommand({
        id = "velis.signIn",
        title = I18n:T("command.signIn"),
        keywords = "velis sign in login server session",
        run = function()
            open()
        end,
    })

    ctx:AddCommand({
        id = "velis.signOut",
        title = I18n:T("command.signOut"),
        keywords = "velis sign out logout",
        hidden = function(): boolean
            return Velis:State().phase ~= "ready"
        end,
        run = function()
            signOut()
        end,
    })

    ctx:AddDialog({
        id = "velis",
        title = I18n:T("dialog.title"),
        render = function(v)
            return v:Memo("dialog", version(), function()
                return dialog(v)
            end)
        end,
    })

    -- The feed's pill in the titlebar while there is something unread; the dialog lists it.
    ctx:AddTitlebarItem({
        id = "velis-notifications",
        show = function()
            local st = Velis:State()
            if st.phase ~= "ready" or feed.unread() == 0 then
                return nil
            end
            return { label = "VELIS", title = I18n:T("notifications.unreadTitle", { count = tostring(feed.unread()) }) }
        end,
        run = function()
            feed.refresh()
            Dialog:Open("velis-notifications")
        end,
    })

    ctx:AddDialog({
        id = "velis-notifications",
        title = I18n:T("notifications.title"),
        render = function(v)
            return v:Memo("notifications", `{rev:Version()}|{feed.unread()}|{#feed.items()}`, function()
                return feed.dialog(v, I18n)
            end)
        end,
    })

    ctx:AddCommand({
        id = "velis.tasks",
        title = I18n:T("tasks.command"),
        keywords = "velis tasks задачи",
        hidden = function(): boolean
            return Velis:State().phase ~= "ready"
        end,
        run = function()
            board.refresh()
            Dialog:Open("velis-tasks")
        end,
    })

    ctx:AddCommand({
        id = "velis.syncHistory",
        title = I18n:T("sync.command"),
        keywords = "velis history sync история",
        requiresSession = true,
        hidden = function(): boolean
            return Velis:State().phase ~= "ready"
        end,
        run = function()
            syncHistory()
        end,
    })

    ctx:AddDialog({
        id = "velis-tasks",
        title = I18n:T("tasks.title"),
        render = function(v)
            return v:Memo("tasks", `{rev:Version()}|{board.filter()}|{board.selected() or 0}`, function()
                return board.dialog(v, I18n)
            end)
        end,
        onDismiss = function()
            board.select(nil)
        end,
    })

    ctx:AddSettingsPage({
        id = "velis",
        icon = "user",
        title = I18n:T("page.title"),
        description = I18n:T("page.description"),
        entries = {
            { id = "velis-session", title = I18n:T("session.title"), keywords = "velis sign in login server session token" },
            { id = "velis-models", title = I18n:T("models.title"), description = I18n:T("models.description"), keywords = "velis models provider litellm opencode.json" },
            { id = "velis-skills", title = I18n:T("skills.title"), description = I18n:T("skills.description"), keywords = "velis skills mcp tools agent" },
        },
        render = function(v)
            return v:Memo("page", version(), function()
                local rows: { UiNode } = { sessionRow(v) }
                local models = modelsRow(v)
                if models ~= nil then
                    table.insert(rows, models)
                end
                table.insert(rows, skillsRow(v))
                return ui.col({ key = "velis-section", w = "full", gap = 16 }, {
                    ui.settingsList({ key = "velis-list" }, rows),
                })
            end)
        end,
    })
end)