//! Check the bytes actually sent through the vendored control-channel writer.
use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::Duration,
};
use suppaftp::{FtpError, FtpStream};

fn invalid<T>(result: Result<T, FtpError>) {
    assert!(
        matches!(result, Err(FtpError::ConnectionError(e)) if e.kind() == ErrorKind::InvalidInput),
        "expected FTP control input containing a line break to fail with InvalidInput"
    );
}

#[test]
fn ftp_rejects_embedded_line_breaks_before_writing() -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let timeout = Duration::from_secs(3);
    let stream = TcpStream::connect_timeout(&listener.local_addr()?, timeout)?;
    let (mut peer, _) = listener.accept()?;
    for socket in [&stream, &peer] {
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
    }
    // Script replies for the greeting, USER, RNFR, a valid CWD and NOOP.
    peer.write_all(b"220 ready\r\n331 password\r\n350 ready\r\n250 ok\r\n200 ok\r\n")?;
    let mut ftp = FtpStream::connect_with_stream(stream)?;
    for arg in ["a\rb", "a\nb", "a\r\nb", "a\r\n"] {
        invalid(ftp.login(arg, ""));
        invalid(ftp.cwd(arg));
        invalid(ftp.mkdir(arg));
        invalid(ftp.rmdir(arg));
        invalid(ftp.rm(arg));
        invalid(ftp.rename(arg, "new"));
        invalid(ftp.site(arg));
        invalid(ftp.custom_command(arg, &[]));
    }
    invalid(ftp.login("guest", "invalid\n"));
    invalid(ftp.rename("old", "new\r"));
    ftp.cwd("два слова")?;
    ftp.noop()?;
    drop(ftp);
    let mut received = String::new();
    peer.read_to_string(&mut received)?;
    assert_eq!(received, "USER guest\r\nRNFR old\r\nCWD два слова\r\nNOOP\r\n");
    Ok(())
}
