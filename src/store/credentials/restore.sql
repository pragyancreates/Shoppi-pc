CREATE TABLE IF NOT EXISTS disabled_classifications(key TEXT PRIMARY KEY) STRICT;
CREATE TABLE IF NOT EXISTS custom_presets(
                key TEXT PRIMARY KEY, label TEXT NOT NULL, aliases TEXT NOT NULL,
                required TEXT NOT NULL, optional TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1
             ) STRICT;
CREATE TABLE IF NOT EXISTS custom_names(
                name TEXT PRIMARY KEY, key TEXT NOT NULL REFERENCES custom_presets(key)
             ) STRICT;
CREATE TABLE IF NOT EXISTS item_specs(
                company TEXT NOT NULL, item TEXT NOT NULL, key TEXT NOT NULL REFERENCES custom_presets(key),
                field TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(company,item,key,field)
             ) STRICT;
CREATE TABLE IF NOT EXISTS suppliers(
        id TEXT PRIMARY KEY, company TEXT NOT NULL, name TEXT NOT NULL,
        contact TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1,
        UNIQUE(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS supplier_terms(
    company TEXT NOT NULL, supplier TEXT NOT NULL, phone TEXT, email TEXT,
    address TEXT, notes TEXT, payment TEXT,
    minimum_milliunits INTEGER CHECK(minimum_milliunits BETWEEN 0 AND 999999999999999),
    PRIMARY KEY(company,supplier), FOREIGN KEY(company,supplier) REFERENCES suppliers(company,id)
) STRICT;
CREATE TABLE IF NOT EXISTS stock_items(
    company_id TEXT, id TEXT, name TEXT NOT NULL, source TEXT NOT NULL, brand TEXT NOT NULL,
    model TEXT NOT NULL, sku TEXT NOT NULL, barcode TEXT NOT NULL, supplier TEXT,
    preset_key TEXT, specs TEXT NOT NULL, price INTEGER NOT NULL CHECK(price>=0),
    cost INTEGER NOT NULL CHECK(cost>=0), gst INTEGER NOT NULL CHECK(gst BETWEEN 0 AND 10000),
    code TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('Tracked','Untracked','Service')),
    opening INTEGER NOT NULL CHECK(opening>=0 AND (kind='Tracked' OR opening=0)),
    needs INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0, category TEXT NOT NULL,
    PRIMARY KEY(company_id,id), FOREIGN KEY(company_id,supplier) REFERENCES suppliers(company,id)
) STRICT;
CREATE TABLE IF NOT EXISTS opening_movements(
    company TEXT,item TEXT,quantity INTEGER NOT NULL CHECK(quantity>0),
    PRIMARY KEY(company,item), FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)
) STRICT;
CREATE TABLE IF NOT EXISTS item_details(
    company TEXT NOT NULL,item TEXT NOT NULL,unit TEXT NOT NULL,description TEXT NOT NULL,
    lead INTEGER NOT NULL CHECK(lead>0),safety REAL NOT NULL CHECK(safety>=1),
    PRIMARY KEY(company,item),FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)
) STRICT;
CREATE TABLE IF NOT EXISTS catalog_imports(
    company TEXT NOT NULL,source TEXT NOT NULL,source_item TEXT NOT NULL,item TEXT NOT NULL,
    PRIMARY KEY(company,source,source_item),
    FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)
) STRICT;
CREATE TABLE IF NOT EXISTS invoice_seals(
    company TEXT NOT NULL,invoice TEXT NOT NULL,PRIMARY KEY(company,invoice)
) STRICT;
CREATE TABLE IF NOT EXISTS balances(company TEXT,item TEXT,units INTEGER NOT NULL,
 PRIMARY KEY(company,item),FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)) STRICT;
CREATE TABLE IF NOT EXISTS adjustments(company TEXT,item TEXT,delta INTEGER NOT NULL,reason TEXT NOT NULL,
 actor TEXT NOT NULL,created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 sale_invoice TEXT,sale_line TEXT,
 FOREIGN KEY(company,item) REFERENCES balances(company,item)) STRICT;
CREATE TABLE IF NOT EXISTS categories(slug TEXT PRIMARY KEY, name TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS company_presets(
             preset_key TEXT PRIMARY KEY, category_slug TEXT NOT NULL REFERENCES categories(slug)
         ) STRICT;
CREATE TABLE IF NOT EXISTS setup_completion(
             id INTEGER PRIMARY KEY CHECK(id=1), completed_at INTEGER NOT NULL
         ) STRICT;
CREATE TABLE onboarding(
                id INTEGER PRIMARY KEY CHECK(id=1),
                step INTEGER NOT NULL CHECK(step BETWEEN 1 AND 5),
                name TEXT NOT NULL, gstin TEXT, state TEXT NOT NULL,
                kind TEXT NOT NULL CHECK(kind IN ('mixed','electronics','grocery','pharmacy','stationery'))
             ) STRICT;
CREATE TABLE IF NOT EXISTS company_settings(
                id INTEGER PRIMARY KEY CHECK(id=1), name TEXT NOT NULL, gstin TEXT NOT NULL,
                state_code TEXT NOT NULL, invoice_prefix TEXT NOT NULL, phone TEXT NOT NULL,
                email TEXT NOT NULL, address TEXT NOT NULL, address_line2 TEXT NOT NULL,
                city TEXT NOT NULL, pincode TEXT NOT NULL, holder TEXT NOT NULL, bank TEXT NOT NULL,
                account TEXT NOT NULL, branch_ifsc TEXT NOT NULL, point INTEGER NOT NULL,
                quantity INTEGER NOT NULL, days INTEGER NOT NULL, safety REAL NOT NULL
             ) STRICT;
CREATE TABLE IF NOT EXISTS reference_vouchers(
 company TEXT,id TEXT,business_date TEXT NOT NULL,kind TEXT NOT NULL
 CHECK(kind IN ('Sales','Purchase','Receipt','Payment','Contra','Journal')),
 number TEXT NOT NULL,party TEXT NOT NULL,particulars TEXT NOT NULL,method TEXT NOT NULL,
 debit INTEGER NOT NULL CHECK(debit>=0),credit INTEGER NOT NULL CHECK(credit>=0),
 PRIMARY KEY(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS buyer_profiles(company TEXT,id TEXT,name TEXT NOT NULL,phone TEXT NOT NULL,village TEXT NOT NULL,PRIMARY KEY(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS opening_debts(company TEXT,buyer TEXT,amount INTEGER NOT NULL CHECK(amount>=0),
PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS buyer_contacts(company TEXT,buyer TEXT,email TEXT NOT NULL,address TEXT NOT NULL,state TEXT NOT NULL,postal TEXT NOT NULL,gstin TEXT NOT NULL,
 PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS opening_details(company TEXT,buyer TEXT,as_of TEXT NOT NULL,note TEXT NOT NULL,
 PRIMARY KEY(company,buyer), FOREIGN KEY(company,buyer) REFERENCES opening_debts(company,buyer)) STRICT;
CREATE TABLE IF NOT EXISTS customer_receipts(
 company TEXT,id TEXT,buyer TEXT NOT NULL,actor TEXT NOT NULL,request BLOB NOT NULL,
 created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,PRIMARY KEY(company,id), UNIQUE(company,id,buyer),
 FOREIGN KEY(company,buyer) REFERENCES buyer_profiles(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_vouchers(
 company TEXT,receipt TEXT,business_date TEXT NOT NULL,sequence INTEGER NOT NULL,number TEXT NOT NULL,
 method TEXT NOT NULL,note TEXT NOT NULL,amount INTEGER NOT NULL CHECK(amount>0),
 PRIMARY KEY(company,receipt),UNIQUE(company,number),UNIQUE(company,business_date,sequence),
 FOREIGN KEY(company,receipt) REFERENCES customer_receipts(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_allocations(
 company TEXT,receipt TEXT,buyer TEXT NOT NULL,position INTEGER,invoice TEXT,amount INTEGER NOT NULL CHECK(amount>0),
 PRIMARY KEY(company,receipt,position),FOREIGN KEY(company,receipt,buyer) REFERENCES customer_receipts(company,id,buyer),
 FOREIGN KEY(company,invoice) REFERENCES invoices(company_id,id)) STRICT;
CREATE TABLE IF NOT EXISTS receipt_reversals(
 company TEXT, receipt TEXT, actor TEXT NOT NULL, reversed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 PRIMARY KEY(company,receipt), FOREIGN KEY(company,receipt) REFERENCES customer_receipts(company,id)) STRICT;
CREATE TABLE IF NOT EXISTS posted_invoices(
    company TEXT, invoice TEXT, number TEXT NOT NULL COLLATE NOCASE, business_date TEXT NOT NULL,
    cashier TEXT NOT NULL, seller TEXT NOT NULL, supply TEXT NOT NULL, taxable INTEGER NOT NULL,
    cgst INTEGER NOT NULL, sgst INTEGER NOT NULL, igst INTEGER NOT NULL, negative INTEGER NOT NULL,
    PRIMARY KEY(company,invoice), UNIQUE(company,number),
    FOREIGN KEY(company,invoice) REFERENCES sales(company_id,invoice_id)) STRICT;
CREATE TABLE IF NOT EXISTS invoice_context(
 company TEXT,invoice TEXT,previous INTEGER,seller TEXT NOT NULL,PRIMARY KEY(company,invoice),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS pending_receipts(
 company TEXT, account BLOB, invoice TEXT NOT NULL, PRIMARY KEY(company,account),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS billed_lines(
 company TEXT,line TEXT,invoice TEXT NOT NULL,position INTEGER NOT NULL,product TEXT NOT NULL,
 description TEXT NOT NULL,model TEXT NOT NULL,hsn TEXT NOT NULL,price INTEGER NOT NULL,gst INTEGER NOT NULL,
 discount INTEGER,note TEXT NOT NULL,taxable INTEGER NOT NULL,cgst INTEGER NOT NULL,sgst INTEGER NOT NULL,
 igst INTEGER NOT NULL,total INTEGER NOT NULL,PRIMARY KEY(company,line),UNIQUE(company,invoice,position),
 FOREIGN KEY(company,line) REFERENCES invoice_items(company_id,id),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;
CREATE TABLE IF NOT EXISTS billed_serials(
 company TEXT,line TEXT,serial TEXT COLLATE NOCASE,PRIMARY KEY(company,line,serial),
 FOREIGN KEY(company,line) REFERENCES billed_lines(company,line)) STRICT;
CREATE TABLE IF NOT EXISTS sales_vouchers(
 company TEXT,invoice TEXT,amount INTEGER NOT NULL,PRIMARY KEY(company,invoice),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;
CREATE TABLE IF NOT EXISTS invoice_drafts(
    company TEXT, account BLOB, submission TEXT NOT NULL, body BLOB NOT NULL,
    PRIMARY KEY(company,account), UNIQUE(company,submission)) STRICT;
CREATE TABLE IF NOT EXISTS invoice_links(
 company TEXT, invoice TEXT, kind TEXT CHECK(kind IN ('allocation','import')), source TEXT,
 PRIMARY KEY(company,invoice,kind,source),
 FOREIGN KEY(company,invoice) REFERENCES posted_invoices(company,invoice)) STRICT;
CREATE TABLE IF NOT EXISTS deleted_invoices(
 company TEXT, invoice TEXT, number TEXT NOT NULL COLLATE NOCASE, actor TEXT NOT NULL,
 removed TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(company,invoice), UNIQUE(company,number)) STRICT;
CREATE TABLE IF NOT EXISTS order_dates(company TEXT, number TEXT,created TEXT NOT NULL,PRIMARY KEY(company,number)) STRICT;
CREATE TABLE IF NOT EXISTS purchase_versions(
 company TEXT, number TEXT, revision INTEGER, snapshot TEXT NOT NULL,
 PRIMARY KEY(company,number,revision)) STRICT;
CREATE TABLE IF NOT EXISTS deliveries(
 company TEXT, token TEXT, number TEXT NOT NULL, voucher TEXT NOT NULL,
 supplier TEXT NOT NULL, day TEXT NOT NULL, amount INTEGER NOT NULL,
 request TEXT NOT NULL, actor TEXT NOT NULL,
 PRIMARY KEY(company,token), UNIQUE(company,voucher)) STRICT;
CREATE TABLE IF NOT EXISTS alert_state(
 account BLOB,event TEXT,state INTEGER NOT NULL,PRIMARY KEY(account,event)) STRICT;
CREATE TABLE IF NOT EXISTS plans(
 company TEXT,item TEXT,point INTEGER,qty INTEGER,previous_point INTEGER,previous_qty INTEGER,
 applied INTEGER DEFAULT 0,hidden INTEGER DEFAULT 0,PRIMARY KEY(company,item)) STRICT;
CREATE TABLE IF NOT EXISTS lead_times(company TEXT,supplier TEXT,days INTEGER,PRIMARY KEY(company,supplier)) STRICT;
CREATE TABLE IF NOT EXISTS tally_batches(
 company TEXT PRIMARY KEY,digest BLOB NOT NULL,payload BLOB NOT NULL,committed INTEGER NOT NULL,actor TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS tally_sources(company TEXT,guid TEXT,record_id TEXT NOT NULL,kind TEXT NOT NULL,
 PRIMARY KEY(company,guid),FOREIGN KEY(company) REFERENCES tally_batches(company)) STRICT;
CREATE TABLE IF NOT EXISTS custom_template_options(
    key TEXT PRIMARY KEY REFERENCES custom_presets(key), definition TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS item_lead_overrides(
 company TEXT,item TEXT,days INTEGER NOT NULL CHECK(days BETWEEN 0 AND 365), PRIMARY KEY(company,item), FOREIGN KEY(company,item) REFERENCES stock_items(company_id,id)) STRICT;
CREATE TABLE IF NOT EXISTS purchase_suppliers(
 company TEXT,voucher TEXT,ledger TEXT NOT NULL,supplier TEXT NOT NULL,
 PRIMARY KEY(company,voucher),FOREIGN KEY(company,voucher) REFERENCES reference_vouchers(company,id),
 FOREIGN KEY(company,supplier) REFERENCES suppliers(company,id)) STRICT;
