# Serial capture and customer payments

Use synthetic companies until production approval. Both Admin and Inventor can capture sold serials and receive payments.

## Capture a sold serial

In Create Invoice, choose a product and quantity. Type or scan into the serial field, or tab past the serial field to the capture buttons. For a photo, choose a local JPEG or PNG containing one label. For a camera, hold the label in view before pressing Capture serial with camera. Review the serial field before adding the line. Escape cancels capture. Existing manual input survives a failed read.

Windows uses the system file chooser and Windows Media Capture through Windows PowerShell. On Linux install Zenity for photo selection and FFmpeg with Video4Linux support for the first camera at `/dev/video0`. Camera access requires the OS permission for the signed-in user. A camera is optional.

## Pair a phone on the shop Wi-Fi

The PC serves a temporary HTTPS page. There is no hosted relay. A one-time network and certificate setup is needed before the first use.

1. Reserve a private IPv4 address for the PC on the shop network. Arrange a TLS certificate with this address as an IP subject alternative name, issued by a CA trusted by the phone. Keep the private key readable only by the authorized OS account and outside company data, exports and version control.
2. Set these environment variables for the desktop app and restart it.

| Variable | Value |
| --- | --- |
| `SHOPPI_SCAN_IP` | The reserved private IPv4 address |
| `SHOPPI_SCAN_CERT` | Absolute path to the PEM certificate chain, leaf first |
| `SHOPPI_SCAN_KEY` | Absolute path to its PEM private key, accessible without an interactive passphrase |

3. Allow TCP port 8443 only from the trusted shop subnet. Keep internet port forwarding off. Client isolation on guest Wi-Fi can prevent phone access. Never bypass a certificate warning.
4. Press **Pair phone on Wi-Fi**. Scan the QR privately with the phone. Anyone who sees the code on that network can submit to the current session. The QR expires after five minutes. The page uses the phone browser's BarcodeDetector when available and also accepts one serial per line.
5. Check the list and send once. Only serial text goes to the PC. If Wi-Fi drops, check the PC and retry the same batch from the open phone tab. A changed batch requires a new pairing. Close the tab when done.
6. Review the received batch on the desktop and press **Use phone serials** or **Cancel capture**. A session accepts at most 50 serials, each at most 120 characters, within the unfilled quantity. The normal line checks apply again on the PC. The session ends on acceptance, cancellation, lock or timeout. No pairing secret goes into books or exports.

The serials become part of the invoice draft. Posting saves them inside the same transaction as the sale. There is no second phone link to complete or retry.

## Receive a payment

In Customers, check the name, phone, village and ID before choosing **Receive payment**. An Admin can edit the original opening debt here. It cannot be lower than the opening amount already paid.

Enter the amount, date, optional note and payment method. Preview shows the opening debt first, then invoices in date, number and ID order. Check the remaining balance and choose **Record payment**. A changed allocation requires a new preview. If interrupted, reopen that customer and check the latest receipt number, amount and outstanding balance before entering another payment.
