def cases(size, interactions=False):
    tally = [dict(type="key", name="k", cmd=True), {"paste": "/app/tally-import"}, "Enter"]
    def tap(key):
        return dict(type="tap", key=key)

    palette = [dict(type="key", name="k", cmd=True)]
    alerts = [tap("notifications")]
    prefs = alerts + [tap("preferences")]
    settings = [tap("settings")]
    width = int(size.split("x")[0])

    def tab(i):
        return settings + (["Left"] * (7-i) if width < 850 and i > 3 else
                           ["Right"] * i if width < 850 else [tap(f"settings-tab-{i}")])

    def scroll(delta):
        return dict(type="wheel", x=width//2, y=440, dy=-delta, precise=True)

    presets = tab(6)
    custom = presets + [tap("create-template")]
    orders = ["g", "p"]
    history = orders + [dict(type="tap", key="po-history")]
    drawer = history + [dict(type="tap", key="new-order")]
    selected = drawer + [{"paste": "Veltrix"}, "Tab", "Enter", {"paste": "AV-00003"}, "Enter"]
    add_field = custom + ([scroll(900)] if width < 530 else []) + [tap("add-field")]
    extra = [
        ("35-suppliers", "imports", orders + [tap("filter-party")], "Veltrix"),
        ("37-supplier", "imports", drawer + [{"paste": "Veltrix"}], "Veltrix Supply"),
        ("52-search", "imports", presets + [tap("preset-library"), {"paste": "Television"}], "Television"),
        ("53-clone", "imports", custom + [tap("template-clone")], "Television"),
        ("38-calendar", "imports", selected + [tap("po-date"), {"paste": "2028-02-01"}, tap("calendar-2")], "Choose date"),
        ("39-manual", "typical", tally + [tap("manual-xml")], "Master XML"),
        ("40-state", "imports", settings + [scroll(365), tap("setting-2")], "Gujarat"),
        ("42-add", "typical", tab(1) + [tap("add-category")], "Category name"),
        ("50-confirm", "typical", tab(5) + [tap("clear-cache")], "Confirm clear"),
        ("54-typed", "imports", add_field + [scroll(800), tap("type-0"), scroll(800), tap("field-type-0-2"), scroll(800)], "Options"),
        ("53-invalid", "imports", custom + [scroll(800), tap("save-template")], "Enter a label"),
        ("56-filters", "typical", palette + [{"paste": "show low stock"}], "status: low_stock"),
        ("56-result", "typical", palette + [{"paste": "Veltrix"}, "Down", "Enter"], "Overview"),
        ("56-empty", "typical", palette + [{"paste": "unmatched-query-381"}], "No matches"),
        ("59-live", "typical", alerts + [tap("alert-tab-2")], "Stock · selected"),
        ("60-live", "typical", alerts + [tap("alert-tab-3")], "PO · selected"),
    ] if interactions else []
    return extra + [
        ("51", "imports", presets, "What you sell"),
        ("52", "imports", presets + [tap("preset-library")], "Search preset library"),
        ("53", "imports", custom, "Save preset"),
        ("54", "imports", add_field, "Field label"),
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
        ("42", "typical", tab(1), "Add Category"),
        ("43", "typical", tab(2), "Reset to Defaults"),
        ("44", "imports", tab(3), "Primary Owner"),
        ("handoff", "typical", tab(4), "WhatsApp status in browser"),
        ("50", "typical", tab(5), "System Information"),
        ("39", "typical", tally, "Choose Tally files"),
        ("35", "imports", orders, "No purchase orders created"),
        ("36", "imports", history, "IMP/300"),
        ("35-live", "typical", orders, "Submitted"),
        ("37", "imports", drawer, "Additional notes"),
        ("38", "imports", selected, "Quantity for"),
    ]
