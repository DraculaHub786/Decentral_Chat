import React from 'react';
import { Icon } from './Icon.jsx';

export function ChatArea() {
  return (
    <div className="chat-area">
      <div id="emptyState" className="empty-state">
        <button
          className="menu-toggle"
          onClick={() => window.toggleSidebar?.()}
          style={{ position: 'absolute', top: 20, left: 20, zIndex: 10 }}
        >
          <Icon name="menu" />
        </button>

        <div className="empty-state-icon"><Icon name="chat" /></div>
        <h3>Pick a conversation</h3>
        <p>Messages stay encrypted between you and the people you choose.</p>
        <div className="empty-actions">
          <button className="btn-primary" onClick={() => window.openNewChat?.()}>
            <Icon name="plus" style={{ width: 17, height: 17 }} />New chat
          </button>
          <button className="btn-secondary" onClick={() => window.openAddContact?.()}>
            <Icon name="uplus" style={{ width: 17, height: 17 }} />Add contact
          </button>
        </div>
      </div>

      <div id="activeChat" style={{ display: 'none', flexDirection: 'column', height: '100%' }}>
        <div className="chat-header">
          <div className="chat-header-left">
            <button
              className="chat-back-btn"
              id="chatBackBtn"
              onClick={() => window.backToChatList?.()}
              title="Back to Chats"
              aria-label="Back to Chats"
            >
              <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M15 18l-6-6 6-6" />
              </svg>
            </button>
            <button className="menu-toggle" onClick={() => window.toggleSidebar?.()} title="Toggle Sidebar">
              <Icon name="menu" />
            </button>
            <div className="avatar" id="activeChatAvatar" style={{ cursor: 'pointer' }} onClick={() => window.openChatAvatarViewer?.()}>
              <Icon name="user" />
            </div>
            <div className="chat-header-info">
              <h3 id="activeChatName">Contact Name</h3>
              <p id="activeChatStatus">online</p>
            </div>
          </div>

          <div className="chat-actions">
            <button className="icon-btn" id="audioCallBtn" onClick={() => window.initiateCall?.('audio')} title="Voice Call">
              <Icon name="phone" />
            </button>
            <button className="icon-btn" id="videoCallBtn" onClick={() => window.initiateCall?.('video')} title="Video Call">
              <Icon name="video" />
            </button>
            <button className="icon-btn" id="groupAudioCallBtn" onClick={() => window.initiateGroupCall?.('audio')} title="Group Voice Call" style={{ display: 'none' }}>
              <Icon name="users" />
            </button>
            <button className="icon-btn" id="groupVideoCallBtn" onClick={() => window.initiateGroupCall?.('video')} title="Group Video Call" style={{ display: 'none' }}>
              <Icon name="users" />
            </button>
            <button className="icon-btn" id="chatSearchBtn" onClick={() => window.searchInChat?.()} title="Search Messages">
              <Icon name="search" />
            </button>
            <button className="icon-btn" onClick={() => window.showChatMenu?.()} title="More">
              <Icon name="more" />
            </button>
          </div>
        </div>

        <div id="offlineBanner" className="offline-banner" style={{ display: 'none' }} role="status">
          <span className="offline-banner-icon" id="offlineBannerIcon"><Icon name="refresh" /></span>
          <span className="offline-banner-text" id="offlineBannerText">Reconnecting... messages send when you're back online</span>
          <button type="button" id="offlineRetryBtn" className="offline-retry-btn" style={{ display: 'none' }} onClick={() => window.retryWebSocketConnection?.()}>
            Retry
          </button>
        </div>

        <div className="messages-container" id="messagesContainer" />

        <div id="typingIndicator" className="typing-indicator" style={{ display: 'none' }}>
          <span id="typingUser">Someone</span> is typing...
        </div>

        <div id="filePreviewContainer" className="file-preview-container" style={{ display: 'none' }}>
          <div id="filePreviewItems" className="file-preview-items" />

          <div id="conversionPanel" className="conversion-panel" style={{ display: 'none' }}>
            <div className="conversion-header">
              <span className="conversion-icon"><Icon name="refresh" /></span>
              <span className="conversion-title">Convert File</span>
              <button
                className="conversion-close-btn"
                onClick={() => window.hideConversionPanel?.()}
                style={{ marginLeft: 'auto', background: 'transparent', border: 'none', color: '#888', cursor: 'pointer', fontSize: 18, padding: '4px 8px' }}
              >
                <Icon name="x" />
              </button>
            </div>
            <div className="conversion-body">
              <div className="conversion-info">
                <span className="current-format" id="currentFormat">JPG</span>
                <span className="conversion-arrow"><Icon name="arrowright" style={{ width: 16, height: 16 }} /></span>
                <select id="targetFormatSelect" className="format-select" onChange={() => window.handleFormatSelection?.()}>
                  <option value="">Select format</option>
                </select>
              </div>
              <button type="button" id="convertFileBtn" className="convert-file-btn" onClick={() => window.convertSelectedFile?.()}>
                <span id="convertBtnText">Convert</span>
                <span id="convertBtnSpinner" className="loading" style={{ display: 'none' }} />
              </button>
              <button type="button" id="convertAllBtn" className="convert-file-btn convert-all-btn" onClick={() => window.convertAllSelectedFiles?.()} style={{ display: 'none' }}>
                <span id="convertAllBtnText">Convert all files</span>
                <span id="convertAllBtnSpinner" className="loading" style={{ display: 'none' }} />
              </button>
              <div id="conversionProgress" className="conversion-progress" style={{ display: 'none' }}>
                <div className="progress-bar">
                  <div className="progress-fill" id="progressFill" />
                </div>
                <div className="progress-text" id="progressText">Converting... 0%</div>
              </div>
            </div>
          </div>
        </div>

        <div id="voiceRecordingIndicator" className="typing-indicator" style={{ display: 'none' }}>
          <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span style={{ width: 10, height: 10, borderRadius: '50%', background: '#ef4444', animation: 'recording-pulse 1s infinite' }} />
            <span style={{ fontWeight: 700 }}>Recording...</span>
          </span>
          <span id="recordingDuration" style={{ fontWeight: 700, color: '#fff', minWidth: 50, textAlign: 'center' }}>0:00</span>
          <button
            onClick={() => window.cancelVoiceRecording?.()}
            style={{ marginLeft: 8, background: 'rgba(229, 72, 77,0.4)', border: '1px solid rgba(255,255,255,0.3)', padding: '6px 14px', borderRadius: 8, color: '#fff', cursor: 'pointer', fontSize: 12, fontWeight: 600, transition: 'all 0.2s' }}
            onMouseOver={(e) => { e.currentTarget.style.background = 'rgba(229, 72, 77,0.6)'; }}
            onMouseOut={(e) => { e.currentTarget.style.background = 'rgba(229, 72, 77,0.4)'; }}
          >
            <Icon name="x" /> Cancel
          </button>
        </div>

        <div className="message-input-container">
          <div className="message-input-wrapper">
            <div className="input-actions">
              <button className="icon-btn file-btn" title="Attach File" onClick={() => window.triggerFileUpload?.()} style={{ cursor: 'pointer', position: 'relative' }}>
                <Icon name="clip" />
              </button>
              <button className="icon-btn image-btn" title="Send Image" onClick={() => window.triggerImageUpload?.()} style={{ cursor: 'pointer', position: 'relative' }}>
                <Icon name="image" />
              </button>
              <input type="file" id="fileInput" multiple accept="*/*" style={{ display: 'none' }} />
              <input type="file" id="imageInput" multiple accept="image/*,video/*" style={{ display: 'none' }} />
              <button className="icon-btn" onClick={() => window.toggleEmojiPicker?.()} title="Emoji" id="emojiBtn">
                <Icon name="smile" />
              </button>
            </div>
            <textarea id="messageInput" placeholder="Write a message" rows={1} />
            <button className="send-btn" onClick={() => window.sendMessage?.()} id="sendBtn" style={{ display: 'none' }}>
              <Icon name="send" />
            </button>
            <button className="voice-record-btn" id="voiceRecordBtn" onClick={() => window.handleVoiceRecordClick?.()} title="Hold to record">
              <Icon name="mic" />
            </button>
          </div>

          <div id="emojiPicker" className="emoji-picker">
            <div className="emoji-picker-header">
              <input type="text" className="emoji-search" placeholder="Search emoji..." onInput={(e) => window.searchEmoji?.(e.target.value)} />
            </div>
            <div className="emoji-categories">
              <button className="emoji-category-btn active" data-category="smileys" onClick={() => window.filterEmojiCategory?.('smileys')}>Smileys</button>
              <button className="emoji-category-btn" data-category="gestures" onClick={() => window.filterEmojiCategory?.('gestures')}>Gestures</button>
              <button className="emoji-category-btn" data-category="people" onClick={() => window.filterEmojiCategory?.('people')}>People</button>
              <button className="emoji-category-btn" data-category="animals" onClick={() => window.filterEmojiCategory?.('animals')}>Animals</button>
              <button className="emoji-category-btn" data-category="food" onClick={() => window.filterEmojiCategory?.('food')}>Food</button>
              <button className="emoji-category-btn" data-category="travel" onClick={() => window.filterEmojiCategory?.('travel')}>Travel</button>
              <button className="emoji-category-btn" data-category="objects" onClick={() => window.filterEmojiCategory?.('objects')}>Objects</button>
              <button className="emoji-category-btn" data-category="symbols" onClick={() => window.filterEmojiCategory?.('symbols')}>Symbols</button>
            </div>
            <div id="emojiSuggestions" className="emoji-suggestions" style={{ display: 'none' }} />
            <div id="emojiGrid" className="emoji-grid" />
          </div>
        </div>
      </div>

      <div id="contactDetailView" className="detail-view" style={{ display: 'none' }}>
        <div className="detail-topbar">
          <button
            className="chat-back-btn detail-back-btn"
            id="contactDetailBackBtn"
            onClick={() => window.backToSectionList?.('contacts')}
            title="Back to Contacts"
            aria-label="Back to Contacts"
          >
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
              <path d="M15 18l-6-6 6-6" />
            </svg>
          </button>
          <button className="menu-toggle" onClick={() => window.toggleSidebar?.()} title="Toggle Sidebar">
            <Icon name="menu" />
          </button>
        </div>
        <div id="contactDetailContent" className="detail-scroll-body" />
      </div>

      <div id="callDetailView" className="detail-view" style={{ display: 'none' }}>
        <div className="detail-topbar">
          <button
            className="chat-back-btn detail-back-btn"
            id="callDetailBackBtn"
            onClick={() => window.backToSectionList?.('calls')}
            title="Back to Calls"
            aria-label="Back to Calls"
          >
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
              <path d="M15 18l-6-6 6-6" />
            </svg>
          </button>
          <button className="menu-toggle" onClick={() => window.toggleSidebar?.()} title="Toggle Sidebar">
            <Icon name="menu" />
          </button>
        </div>
        <div id="callDetailContent" className="detail-scroll-body" />
      </div>
    </div>
  );
}
