--!strict
-- The VELIS session (`plugins/velis`): the dialog that sets the server and signs in, the session
-- in the profile's settings, and signing out. The host owns the token, the cookie and their
-- renewal (`Velis` service, `features/velis` over `vcode-velis-client`); this plugin draws and asks.

local plugin = require("@vcode/plugin")
local ui = require("@vcode/ui")

local LABEL = { size = 13, weight = "medium" :: FontWeight, lineHeight = 16, color = "text-chrome" :: Color }
local ERROR = { key = "velis-error", size = 11, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-danger" :: Color }
local NOTE = { size = 12, weight = "regular" :: FontWeight, lineHeight = 16, wrap = true, color = "text-muted" :: Color }

return plugin.defineWindow(function(ctx)
    local I18n = ctx:GetService("I18n")
    local Dialog = ctx:GetService("Dialog")
    local Toast = ctx:GetService("Toast")
    local Velis = ctx:GetService("Velis")

    local server = ctx:CreateEditor("")
    local username = ctx:CreateEditor("")
    local password = ctx:CreateEditor("")
    local rev = ctx:CreateSignal()
    local formError: string? = nil

    Velis.StateChanged:Connect(function()
        rev:Fire()
    end)

    -- The kept session, read back once the window is up.
    task.spawn(function()
        Velis:RestoreAsync()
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

    ctx:AddSettingsPage({
        id = "velis",
        icon = "user",
        title = I18n:T("page.title"),
        description = I18n:T("page.description"),
        entries = {
            { id = "velis-session", title = I18n:T("session.title"), keywords = "velis sign in login server session token" },
        },
        render = function(v)
            return v:Memo("page", version(), function()
                return ui.col({ key = "velis-section", w = "full", gap = 16 }, {
                    ui.settingsList({ key = "velis-list" }, { sessionRow(v) }),
                })
            end)
        end,
    })
end)