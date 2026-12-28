def cases(size, interactions=False):
    tally = [dict(type="key", name="k", cmd=True), {"paste": "/app/tally-import"}, "Enter"]
    def tap(key):
        return dict(type="tap", key=key)

    palette = [dict(type="key", name="k", cmd=True)]
    alerts = [tap("notifications")]
    prefs = alerts + [tap("preferences")]
    settings = [tap("settings")]
    presets = settings + [tap("settings-tab-6")]
    custom = presets + [tap("create-template")]
    orders = ["g", "p"]
    history = orders + [dict(type="tap", key="po-history")]
    drawer = history + [dict(type="tap", key="new-order")]
    selected = drawer + [{"paste": "Veltrix"}, "Tab", "Enter", {"paste": "AV-00003"}, "Enter"]
    extra = [
        ("38-calendar", "imports", selected + [tap("po-date"), {"paste": "2028-02-01"}, tap("calendar-2")], "Choose date"),
        ("39-manual", "typical", tally + [tap("manual-xml")], "Master XML"),
        ("40-state", "imports", settings + [tap("setting-2")], "Gujarat"),
        ("42-add", "typical", settings + [tap("settings-tab-1"), tap("add-category")], "Category name"),
        ("50-confirm", "typical", settings + [tap("settings-tab-5"), tap("clear-cache")], "Confirm clear"),
        ("54-typed", "imports", custom + [tap("add-field"), tap("type-0"), tap("field-type-0-2")], "Options"),
        ("53-invalid", "imports", custom + [tap("save-template")], "Enter a label"),
        ("56-empty", "typical", palette + [{"paste": "unmatched-query-381"}], "No matches"),
        ("59-live", "typical", alerts + [tap("alert-tab-2")], "Stock · selected"),
        ("60-live", "typical", alerts + [tap("alert-tab-3")], "PO · selected"),
    ] if interactions else []
    return extra + [
        ("51", "imports", presets, "What you sell"),
        ("52", "imports", presets + [tap("preset-library")], "Search preset library"),
        ("53", "imports", custom, "Save preset"),
        ("54", "imports", custom + [tap("add-field")], "Field label"),
        ("55", "typical", palette, "Selected: Dashboard"),
        ("56", "typical", palette + [{"paste":"Veltrix"}], "Items"),
        ("57-live", "typical", alerts, "Mark all read"),
        ("57", "imports", alerts, "No notifications"),
        ("58", "imports", alerts + [tap("alert-tab-1")], "Unread · selected"),
        ("59", "imports", alerts + [tap("alert-tab-2")], "Stock · selected"),
        ("60", "imports", alerts + [tap("alert-tab-3")], "PO · selected"),
        ("61", "imports", prefs, "Low Stock Alerts · Off"),
        ("40", "imports", settings, "Seller Profile"),
        ("41", "imports", settings + [dict(type="wheel", x=int(size.split("x")[0])//2,y=440,dy=-365 if size=="1910x980" else -2400,precise=True)], "Account number"),
        ("42", "typical", settings + [tap("settings-tab-1")], "Add Category"),
        ("43", "typical", settings + [tap("settings-tab-2")], "Reset to Defaults"),
        ("44", "imports", settings + [tap("settings-tab-3")], "Primary Owner"),
        ("handoff", "typical", settings + [tap("settings-tab-4")], "WhatsApp status in browser"),
        ("50", "typical", settings + [tap("settings-tab-5")], "System Information"),
        ("39", "typical", tally, "Choose Tally files"),
        ("35", "imports", orders, "No purchase orders created"),
        ("36", "imports", history, "IMP/300"),
        ("35-live", "typical", orders, "Submitted"),
        ("37", "imports", drawer, "Additional notes"),
        ("38", "imports", selected, "Quantity for"),
    ]
