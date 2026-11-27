//! Spike: what GSMTC reports for the current media session.
//! `cargo run -p island-win --example media_probe`

use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
use windows::Storage::Streams::{DataReader, InputStreamOptions};

fn main() -> windows::core::Result<()> {
    let manager = Manager::RequestAsync()?.get()?;
    for s in manager.GetSessions()? {
        println!("session: {}", s.SourceAppUserModelId()?);
    }
    let Ok(session) = manager.GetCurrentSession() else {
        println!("no current session");
        return Ok(());
    };
    println!("current: {}", session.SourceAppUserModelId()?);
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    println!("title={:?} artist={:?} album={:?}", props.Title()?, props.Artist()?, props.AlbumTitle()?);
    let info = session.GetPlaybackInfo()?;
    println!("status={:?} rate={:?}", info.PlaybackStatus()?, info.PlaybackRate().ok().and_then(|r| r.Value().ok()));
    let c = info.Controls()?;
    println!("can prev={} play={} pause={} next={} seek={}", c.IsPreviousEnabled()?, c.IsPlayEnabled()?, c.IsPauseEnabled()?, c.IsNextEnabled()?, c.IsPlaybackPositionEnabled()?);
    let t = session.GetTimelineProperties()?;
    println!(
        "position={:.1}s end={:.1}s updated={}",
        t.Position()?.Duration as f64 / 1e7,
        t.EndTime()?.Duration as f64 / 1e7,
        t.LastUpdatedTime()?.UniversalTime
    );
    if let Ok(thumb) = props.Thumbnail() {
        let stream = thumb.OpenReadAsync()?.get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.SetInputStreamOptions(InputStreamOptions::ReadAhead)?;
        let n = reader.LoadAsync(size)?.get()?;
        println!("thumbnail: {} bytes, type {:?}", n, stream.ContentType()?);
    }
    Ok(())
}
