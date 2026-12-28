# Cloud attachments

Open a cloud note's discussion panel and choose **Attach file**. Select one nonempty file up to 16 MiB and keep the note open until the upload completes. The app appends a Markdown link at the end of the document. Open the same panel to download a linked file. Desktop prompts for a new file location and refuses to overwrite an existing file. Browser downloads use the browser's download manager and settings. SynapBuddy never opens a downloaded file automatically.

An attachment is accessible to members of its cloud workspace. Both transfers require an online session. The following link references a text file containing the three bytes `abc`.

~~~md
[example.txt](synap-asset:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad)
~~~

The 64 lowercase hexadecimal characters are the SHA-256 digest of the bytes. The client checks the digest after upload and before saving a download. The label is a filename suggestion. Path separators, markup and unsafe characters are sanitized. Repeated references to the same digest appear once in the discussion panel. Markdown code blocks containing example links are ignored.

Copying a note to another workspace transfers its link text only. Local exports and the offline sync cache do not contain the attachment bytes. Back up files separately. Removing a link leaves the server copy intact so that other notes and earlier versions can still refer to it. An interrupted or abandoned upload may also leave an unlinked file on the server.
