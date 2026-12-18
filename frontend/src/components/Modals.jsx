import React from 'react';
import { Icon } from './Icon.jsx';

export function Modals() {
  return (
    <>
      <div id="userMenuModal" className="modal">
        <div className="modal-content glass-strong">
          <div className="modal-header">
            <h2 className="modal-title">Menu</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('userMenuModal')}><Icon name="x" /></button>
          </div>
          <div className="user-list">
            <div className="user-item" onClick={() => window.openProfileSettings?.()}><Icon name="sliders" /> Settings</div>
            <div className="user-item" onClick={() => window.openPhoneVerification?.()}><Icon name="phone" /> Verify Phone</div>
            <div className="user-item" onClick={() => window.loadCallHistory?.()}><Icon name="phone" /> Call History</div>
            <div className="user-item" onClick={() => window.openContactsManager?.()}><Icon name="users" /> Manage Contacts</div>
            <div className="user-item" onClick={() => window.logout?.()} style={{ color: '#E5484D' }}><Icon name="out" /> Logout</div>
          </div>
        </div>
      </div>

      <div id="phoneVerificationModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 480 }}>
          <div className="modal-header">
            <h2 className="modal-title">Verify Phone Number</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('phoneVerificationModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div id="phoneVerificationStep1">
              <div className="form-group">
                <label>Phone Number</label>
                <input type="tel" id="phoneVerificationInput" placeholder="1234567890" />
              </div>
              <button className="btn-primary" onClick={() => window.sendPhoneVerification?.()} style={{ width: '100%', marginTop: 6 }}>Send Code</button>
            </div>
            <div id="phoneVerificationStep2" style={{ display: 'none' }}>
              <p style={{ marginBottom: 20, color: 'var(--text-secondary)', fontSize: 14 }}>
                We sent a verification code to <strong id="verificationPhone" style={{ color: 'var(--accent-amber)' }} />
              </p>
              <div className="form-group">
                <label>Verification Code</label>
                <input type="text" id="phoneVerificationCode" placeholder="Enter 6-digit code" maxLength={6} />
              </div>
              <button className="btn-primary" onClick={() => window.verifyPhoneCode?.()} style={{ width: '100%', marginTop: 6 }}>Verify</button>
              <button className="action-btn" onClick={() => window.sendPhoneVerification?.()} style={{ marginTop: 10, width: '100%' }}>Resend Code</button>
            </div>
          </div>
        </div>
      </div>

      <div id="addContactModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 500 }}>
          <div className="modal-header">
            <h2 className="modal-title">Add Contact</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('addContactModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div className="form-group">
              <label>Search by Username, Email or Phone</label>
              <input type="text" id="contactSearchInput" placeholder="Enter username, email or phone" />
            </div>
            <button className="btn-primary" onClick={() => window.searchAndAddContact?.()} style={{ width: '100%' }}>Search &amp; Add</button>
            <div id="addContactSearchResults" className="user-list" style={{ marginTop: 20, display: 'none', padding: 0 }} />
          </div>
        </div>
      </div>

      <div id="newChatModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520, maxHeight: '82vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">New Chat</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('newChatModal')}><Icon name="x" /></button>
          </div>
          <div id="contactsForChat" className="modal-scroll-body user-list" />
        </div>
      </div>

      <div id="createGroupModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520, maxHeight: '85vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Create Group</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('createGroupModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div className="form-group">
              <label>Group Name</label>
              <input type="text" id="groupName" placeholder="Enter group name" />
            </div>
            <div className="form-group">
              <label>Description (Optional)</label>
              <input type="text" id="groupDescription" placeholder="Group description" />
            </div>
            <div className="form-group">
              <label>Select Members</label>
              <div id="createGroupMembersList" className="group-members-list" />
            </div>
            <button className="btn-primary" onClick={() => window.createGroup?.()} style={{ width: '100%', marginTop: 10 }}>Create Group</button>
          </div>
        </div>
      </div>

      <div id="callHistoryModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 540, maxHeight: '82vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Call History</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('callHistoryModal')}><Icon name="x" /></button>
          </div>
          <div id="callHistoryList" className="modal-scroll-body user-list" />
        </div>
      </div>

      <div id="contactsManagerModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 540, maxHeight: '82vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Contacts</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('contactsManagerModal')}><Icon name="x" /></button>
          </div>
          <div id="contactsManagerList" className="modal-scroll-body user-list" />
        </div>
      </div>

      <div id="settingsModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 760, maxHeight: '88vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Settings</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('settingsModal')}><Icon name="x" /></button>
          </div>

          <div className="settings-tabs">
            <button className="settings-tab-btn active" onClick={(e) => window.switchSettingsTab?.('profile', e.currentTarget)}><Icon name="user" /> Profile</button>
            <button className="settings-tab-btn" onClick={(e) => window.switchSettingsTab?.('privacy', e.currentTarget)}><Icon name="lock" /> Privacy</button>
            <button className="settings-tab-btn" onClick={(e) => window.switchSettingsTab?.('security', e.currentTarget)}><Icon name="shield" /> Security</button>
          </div>

          <div className="modal-scroll-body">
            <div id="settingsTab-profile" className="settings-tab-panel active">
              <div style={{ textAlign: 'center', padding: '12px 0 20px' }}>
                <div className="avatar-preview-wrapper">
                  <div className="avatar-preview" id="settingsAvatarPreview" onClick={() => document.getElementById('avatarUpload')?.click()} title="Change photo">
                    <Icon name="user" />
                    <div className="avatar-hover-overlay">
                      <Icon name="cam" />
                      <span>Change</span>
                    </div>
                  </div>
                  <div className="avatar-upload-badge" onClick={() => document.getElementById('avatarUpload')?.click()} title="Change photo">
                    <Icon name="cam" />
                  </div>
                </div>
                <input type="file" id="avatarUpload" accept="image/*" style={{ display: 'none' }} />
                <p style={{ fontSize: 12, color: 'var(--text-muted)', margin: 0 }}>Tap to change photo</p>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon"><Icon name="user" /></div>
                  <h3>Identity</h3>
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                  <div className="form-group" style={{ margin: 0 }}>
                    <label>Username</label>
                    <input type="text" id="settingsUsername" placeholder="Your username" />
                  </div>
                  <div className="form-group" style={{ margin: 0 }}>
                    <label>Email <span style={{ color: 'var(--text-muted)', fontWeight: 500, fontSize: 11, textTransform: 'none' }}>· Cannot be changed</span></label>
                    <input type="email" id="settingsEmail" placeholder="your@email.com" readOnly style={{ opacity: 0.65, cursor: 'not-allowed' }} />
                  </div>
                  <div className="form-group" style={{ margin: 0 }}>
                    <label>Bio</label>
                    <textarea id="settingsBio" placeholder="Tell people a little about yourself…" rows={3} />
                  </div>
                </div>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon"><Icon name="phone" /></div>
                  <h3>Phone</h3>
                </div>
                <div className="setting-item" style={{ borderBottom: 'none', padding: '4px 0 0' }}>
                  <div className="setting-item-icon"><Icon name="phone" /></div>
                  <div className="setting-item-text">
                    <div id="settingsPhone" className="setting-label" style={{ color: 'var(--accent-amber)' }}>Not set</div>
                    <div className="setting-description"><span id="phoneVerificationStatus">Not verified</span></div>
                  </div>
                  <button
                    className="action-btn"
                    onClick={() => {
                      window.openPhoneVerification?.();
                      window.closeModal?.('settingsModal');
                    }}
                    style={{ width: 'auto', minWidth: 0, maxWidth: 'fit-content', padding: '8px 18px', marginLeft: 'auto', flexShrink: 0 }}
                  >
                    Verify
                  </button>
                </div>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon"><Icon name="sun" /></div>
                  <h3>Appearance &amp; Theme</h3>
                </div>
                <div className="setting-item">
                  <div className="setting-item-icon"><Icon name="sun" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Dark Theme</div>
                    <div className="setting-description">Switch between Cyber Obsidian and Alabaster Spatial Glass themes</div>
                  </div>
                  <label className="switch">
                    <input type="checkbox" id="settingsThemeToggle" defaultChecked onChange={(e) => window.toggleTheme?.(e.target.checked ? 'dark' : 'light')} />
                    <span className="slider" />
                  </label>
                </div>
              </div>

              <button className="btn-primary" onClick={() => window.saveSettings?.()} style={{ marginTop: 10, marginBottom: 8, width: '100%' }}>
                <Icon name="check" /> Save Profile
              </button>
            </div>

            <div id="settingsTab-privacy" className="settings-tab-panel">
              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon blue"><Icon name="bell" /></div>
                  <h3>Notifications</h3>
                </div>
                <div className="setting-item">
                  <div className="setting-item-icon"><Icon name="bell" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Push Notifications</div>
                    <div className="setting-description">Receive alerts for new messages</div>
                  </div>
                  <label className="switch"><input type="checkbox" id="notificationsSetting" defaultChecked /><span className="slider" /></label>
                </div>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon purple"><Icon name="eye" /></div>
                  <h3>Visibility</h3>
                </div>
                <div className="setting-item">
                  <div className="setting-item-icon"><Icon name="check" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Read Receipts</div>
                    <div className="setting-description">Let others see when you've read their messages</div>
                  </div>
                  <label className="switch"><input type="checkbox" id="readReceiptsSetting" defaultChecked /><span className="slider" /></label>
                </div>
                <div className="setting-item">
                  <div className="setting-item-icon"><Icon name="sliders" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Typing Indicator</div>
                    <div className="setting-description">Show "typing…" when you compose a message</div>
                  </div>
                  <label className="switch"><input type="checkbox" id="typingIndicatorSetting" defaultChecked /><span className="slider" /></label>
                </div>
                <div className="setting-item">
                  <div className="setting-item-icon"><Icon name="user" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Online Status</div>
                    <div className="setting-description">Show your active status to contacts</div>
                  </div>
                  <label className="switch"><input type="checkbox" id="onlineStatusSetting" defaultChecked /><span className="slider" /></label>
                </div>
              </div>

              <button className="btn-primary" onClick={() => window.saveSettings?.()} style={{ marginBottom: 4, width: '100%' }}>
                <Icon name="check" /> Save Privacy
              </button>
            </div>

            <div id="settingsTab-security" className="settings-tab-panel">
              <div id="e2eStatusCard" className="security-status-card inactive" style={{ marginBottom: 16 }}>
                <div className="security-status-icon" id="e2eStatusIcon"><Icon name="unlock" /></div>
                <div className="security-status-text">
                  <h4 id="e2eStatusTitle">Encryption Initialising…</h4>
                  <p id="e2eStatusDesc">Setting up your end-to-end encrypted keys. This only happens once.</p>
                </div>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon green"><Icon name="key" /></div>
                  <h3>End-to-End Encryption</h3>
                </div>
                <div className="setting-item" style={{ cursor: 'default' }}>
                  <div className="setting-item-icon"><Icon name="lock" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Messages</div>
                    <div className="setting-description">All direct messages use ECDH P-256 + AES-GCM 256-bit</div>
                  </div>
                  <span style={{ fontSize: 18 }} id="e2eMsgBadge"><Icon name="refresh" /></span>
                </div>
                <div className="setting-item" style={{ cursor: 'default' }}>
                  <div className="setting-item-icon"><Icon name="phone" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Calls</div>
                    <div className="setting-description">Voice &amp; video calls use DTLS-SRTP end-to-end</div>
                  </div>
                  <span style={{ fontSize: 18 }}><Icon name="check" /></span>
                </div>
                <div className="setting-item" style={{ flexDirection: 'column', alignItems: 'flex-start', gap: 8, cursor: 'default' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 12, width: '100%' }}>
                    <div className="setting-item-icon"><Icon name="key" /></div>
                    <div className="setting-item-text">
                      <div className="setting-label">Your Public Key</div>
                      <div className="setting-description">Share this with contacts to verify your identity</div>
                    </div>
                  </div>
                  <div id="publicKeyDisplay" className="encryption-key-info" style={{ width: '100%', boxSizing: 'border-box' }}>Generating…</div>
                </div>
              </div>

              <div className="settings-section">
                <div className="settings-section-header">
                  <div className="settings-section-icon rose"><Icon name="alert" /></div>
                  <h3>Key Management</h3>
                </div>
                <div className="setting-item" onClick={() => window.regenerateKeys?.()} style={{ cursor: 'pointer' }}>
                  <div className="setting-item-icon"><Icon name="refresh" /></div>
                  <div className="setting-item-text">
                    <div className="setting-label">Regenerate Keys</div>
                    <div className="setting-description">Create new encryption keys (will break existing chats)</div>
                  </div>
                  <span className="setting-chevron">›</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div id="contextMenuBackdrop" className="context-menu-backdrop" />

      <div id="messageContextMenu" className="message-context-menu" style={{ display: 'none' }}>
        <div className="context-menu-handle" style={{ display: 'none' }} />
        <div className="context-menu-item" onClick={() => window.copyMessage?.()}><span className="menu-icon"><Icon name="copy" /></span><span>Copy Text</span></div>
        <div className="context-menu-item" onClick={() => window.replyToMessage?.()}><span className="menu-icon"><Icon name="reply" /></span><span>Reply</span></div>
        <div className="context-menu-item" onClick={() => window.openForwardMessage?.()}><span className="menu-icon"><Icon name="fwd" /></span><span>Forward Message</span></div>
        <div className="context-menu-divider" />
        <div className="context-menu-item" id="editMenuItem" onClick={() => window.editMessage?.()}><span className="menu-icon"><Icon name="edit" /></span><span>Edit Message</span></div>
        <div className="context-menu-divider" />
        <div className="context-menu-item danger" onClick={() => window.deleteMessageForMe?.()}><span className="menu-icon"><Icon name="trash" /></span><span>Delete for Me</span></div>
        <div className="context-menu-item danger" id="deleteForAllMenuItem" onClick={() => window.deleteMessageForAll?.()}><span className="menu-icon"><Icon name="x" /></span><span>Delete for Everyone</span></div>
      </div>

      <div id="editMessageModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 500 }}>
          <div className="modal-header">
            <h2 className="modal-title">Edit Message</h2>
            <button className="close-btn" onClick={() => window.cancelEdit?.()}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div className="form-group">
              <label>Message</label>
              <textarea id="editMessageText" rows={4} placeholder="Type your message..." />
            </div>
            <div style={{ display: 'flex', gap: 12, marginTop: 14 }}>
              <button className="btn-primary" onClick={() => window.saveEditedMessage?.()} style={{ flex: 1 }}><Icon name="check" /> Save</button>
              <button className="action-btn" onClick={() => window.cancelEdit?.()} style={{ flex: 1, background: 'rgba(229, 72, 77, 0.15)', borderColor: 'rgba(229, 72, 77, 0.35)', color: '#F0787C' }}>Cancel</button>
            </div>
          </div>
        </div>
      </div>

      <div id="forwardMessageModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520, maxHeight: '85vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Forward Message</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('forwardMessageModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div className="form-group" style={{ marginBottom: 12 }}>
              <input type="text" id="forwardSearchInput" placeholder="Search chats..." onInput={(e) => window.filterForwardChats?.(e.target.value)} />
            </div>
            <div id="forwardSelectedCount" style={{ display: 'none', padding: '10px 14px', background: 'var(--accent-amber-subtle)', border: '1px solid var(--accent-amber-border)', borderRadius: 14, marginBottom: 12, color: 'var(--accent-amber)', fontSize: 13.5, textAlign: 'center', fontWeight: 600 }}>
              <span id="forwardSelectedCountText">0 chats selected</span>
            </div>
            <div id="forwardChatsList" className="user-list" style={{ flex: 1, overflowY: 'auto', maxHeight: 380, marginBottom: 16, padding: 0 }} />
            <button type="button" className="btn-primary" onClick={() => window.confirmForward?.()} id="forwardButton" style={{ width: '100%', opacity: 0.5 }}>
              <span id="forwardButtonText"><Icon name="fwd" /> Forward</span>
              <span id="forwardButtonLoading" style={{ display: 'none' }}>Forwarding...</span>
            </button>
          </div>
        </div>
      </div>

      <div id="chatMenuModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520, maxHeight: '88vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Chat Info</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('chatMenuModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div style={{ textAlign: 'center', padding: '10px 0 20px' }}>
              <div id="chatMenuAvatar" className="avatar" style={{ width: 88, height: 88, fontSize: 42, margin: '0 auto 14px', borderRadius: 26, border: '2px solid var(--glass-border)', boxShadow: 'var(--accent-violet-glow)' }}><Icon name="user" /></div>
              <h3 id="chatMenuName" style={{ fontSize: 22, fontWeight: 700, marginBottom: 4, color: 'var(--text-primary)' }}>Chat Name</h3>
              <p id="chatMenuType" style={{ color: 'var(--text-secondary)', fontSize: 13.5, fontWeight: 500 }}>Direct Chat</p>
            </div>
            <div className="settings-section">
              <h3>Actions</h3>
              <div className="setting-item" onClick={() => window.muteChat?.()}>
                <div>
                  <div className="setting-label">Mute Notifications</div>
                  <div className="setting-description">Stop receiving notifications from this chat</div>
                </div>
                <label className="switch"><input type="checkbox" id="chatMuteSetting" /><span className="slider" /></label>
              </div>
              <div className="setting-item" onClick={() => window.viewChatMedia?.()}>
                <div>
                  <div className="setting-label"><Icon name="clip" /> Media &amp; Files</div>
                  <div className="setting-description">View shared photos, videos, and documents</div>
                </div>
                <span className="setting-chevron"><Icon name="arrowright" style={{ width: 16, height: 16 }} /></span>
              </div>
              <div className="setting-item" onClick={() => window.searchInChat?.()}>
                <div>
                  <div className="setting-label"><Icon name="search" /> Search Messages</div>
                  <div className="setting-description">Find messages in this chat</div>
                </div>
                <span className="setting-chevron"><Icon name="arrowright" style={{ width: 16, height: 16 }} /></span>
              </div>
            </div>

            <div className="settings-section" id="groupInfoSection" style={{ display: 'none' }}>
              <h3>Group Info</h3>
              <div className="setting-item" onClick={() => window.viewGroupMembers?.()}>
                <div>
                  <div className="setting-label"><Icon name="users" /> Members</div>
                  <div className="setting-description" id="memberCount">0 members</div>
                </div>
                <span className="setting-chevron"><Icon name="arrowright" style={{ width: 16, height: 16 }} /></span>
              </div>
              <div className="setting-item" onClick={() => window.editGroupInfo?.()}>
                <div>
                  <div className="setting-label"><Icon name="edit" /> Edit Group Info</div>
                  <div className="setting-description">Change name, photo, and description</div>
                </div>
                <span className="setting-chevron"><Icon name="arrowright" style={{ width: 16, height: 16 }} /></span>
              </div>
            </div>

            <div className="settings-section danger-section" style={{ marginTop: 18 }}>
              <h3 style={{ color: 'var(--status-busy)' }}>Danger Zone</h3>
              <div className="setting-item" onClick={() => window.clearChatHistory?.()} style={{ cursor: 'pointer' }}>
                <div>
                  <div className="setting-label" style={{ color: '#F0787C' }}><Icon name="trash" /> Clear Chat History</div>
                  <div className="setting-description">Delete all messages from this chat</div>
                </div>
              </div>
              <div className="setting-item" onClick={() => window.blockUser?.()} id="blockUserItem" style={{ cursor: 'pointer', display: 'none' }}>
                <div>
                  <div className="setting-label" style={{ color: '#F0787C' }}><Icon name="ban" /> Block User</div>
                  <div className="setting-description">Block this user from messaging you</div>
                </div>
              </div>
              <div className="setting-item" onClick={() => window.leaveChat?.()} style={{ cursor: 'pointer' }}>
                <div>
                  <div className="setting-label" style={{ color: '#F0787C' }}><Icon name="out" /> Leave Chat</div>
                  <div className="setting-description">Exit and delete this chat</div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div id="mediaFilesModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 820, maxHeight: '88vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Media &amp; Files</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('mediaFilesModal')}><Icon name="x" /></button>
          </div>
          <div className="media-filter-bar">
            <button className="media-filter-btn active" data-filter="all" onClick={() => window.filterMediaFiles?.('all')}>All</button>
            <button className="media-filter-btn" data-filter="image" onClick={() => window.filterMediaFiles?.('image')}>Photos</button>
            <button className="media-filter-btn" data-filter="video" onClick={() => window.filterMediaFiles?.('video')}>Videos</button>
            <button className="media-filter-btn" data-filter="audio" onClick={() => window.filterMediaFiles?.('audio')}>Audio</button>
            <button className="media-filter-btn" data-filter="document" onClick={() => window.filterMediaFiles?.('document')}>Documents</button>
          </div>
          <div id="mediaGrid" className="modal-scroll-body">
            <div style={{ textAlign: 'center', color: 'var(--text-muted)', padding: 40 }}>
              <div className="loading" />
              <p style={{ marginTop: 15 }}>Loading media...</p>
            </div>
          </div>
        </div>
      </div>

      <div id="searchMessagesModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 620, maxHeight: '88vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Search Messages</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('searchMessagesModal')}><Icon name="x" /></button>
          </div>
          <div style={{ padding: '16px 24px 12px', borderBottom: '1px solid var(--glass-border-subtle)', flexShrink: 0 }}>
            <input type="text" id="messageSearchInput" placeholder="Search for messages in this conversation..." onInput={(e) => window.searchMessages?.(e.target.value)} />
          </div>
          <div id="searchResults" className="modal-scroll-body">
            <div id="search-results" className="search-results">
              <div style={{ textAlign: 'center', color: 'var(--text-muted)', padding: 40 }}>
                <p style={{ fontSize: 40, marginBottom: 10 }}><Icon name="search" /></p>
                <p>Type to search messages</p>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div id="groupMembersModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520, maxHeight: '88vh' }}>
          <div className="modal-header">
            <h2 className="modal-title">Group Members</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('groupMembersModal')}><Icon name="x" /></button>
          </div>
          <div id="groupMembersList" className="modal-scroll-body">
            <div style={{ textAlign: 'center', color: 'var(--text-muted)', padding: 40 }}>
              <div className="loading" />
              <p style={{ marginTop: 15 }}>Loading members...</p>
            </div>
          </div>
          <div className="modal-footer" style={{ padding: '16px 24px' }}>
            <button className="btn-primary" onClick={() => window.showAddMembersDialog?.()} style={{ width: '100%' }}><Icon name="plus" /> Add Members</button>
          </div>
        </div>
      </div>

      <div id="editGroupModal" className="modal">
        <div className="modal-content glass-strong" style={{ maxWidth: 520 }}>
          <div className="modal-header">
            <h2 className="modal-title">Edit Group Info</h2>
            <button className="close-btn" onClick={() => window.closeModal?.('editGroupModal')}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body">
            <div style={{ textAlign: 'center', marginBottom: 22 }}>
              <div id="editGroupAvatar" className="avatar" style={{ width: 88, height: 88, fontSize: 42, margin: '0 auto', borderRadius: 26, border: '2px solid var(--glass-border)', boxShadow: 'var(--accent-violet-glow)' }}><Icon name="users" /></div>
              <button onClick={() => document.getElementById('groupAvatarUpload')?.click()} className="action-btn" style={{ marginTop: 12, display: 'inline-flex', alignItems: 'center', gap: 8, padding: '8px 18px' }}>
                <Icon name="cam" /> Change Photo
              </button>
              <input type="file" id="groupAvatarUpload" accept="image/*" style={{ display: 'none' }} />
            </div>
            <div className="form-group">
              <label>Group Name</label>
              <input type="text" id="editGroupName" placeholder="Enter group name" />
            </div>
            <div className="form-group">
              <label>Description</label>
              <textarea id="editGroupDescription" placeholder="Group description (optional)" rows={3} />
            </div>
            <button className="btn-primary" onClick={() => window.saveGroupChanges?.()} style={{ width: '100%', marginTop: 8 }}><Icon name="check" /> Save Changes</button>
          </div>
        </div>
      </div>

      <div id="customAlertModal" className="modal" style={{ zIndex: 10000 }}>
        <div className="modal-content glass-strong" style={{ maxWidth: 450 }}>
          <div className="modal-header">
            <h2 className="modal-title" id="customAlertTitle">Notice</h2>
            <button className="close-btn" onClick={() => window.closeCustomAlert?.()}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body" id="customAlertMessage" style={{ color: 'var(--text-primary)', lineHeight: 1.6, whiteSpace: 'pre-wrap', fontSize: 15 }} />
          <div className="modal-footer">
            <button className="btn-primary" onClick={() => window.closeCustomAlert?.()} style={{ minWidth: 100 }}>OK</button>
          </div>
        </div>
      </div>

      <div id="customConfirmModal" className="modal" style={{ zIndex: 10000 }}>
        <div className="modal-content glass-strong" style={{ maxWidth: 450 }}>
          <div className="modal-header">
            <h2 className="modal-title" id="customConfirmTitle">Confirm</h2>
            <button className="close-btn" onClick={() => window.closeCustomConfirm?.(false)}><Icon name="x" /></button>
          </div>
          <div className="modal-scroll-body" id="customConfirmMessage" style={{ color: 'var(--text-primary)', lineHeight: 1.6, whiteSpace: 'pre-wrap', fontSize: 15 }} />
          <div className="modal-footer">
            <button className="btn-secondary" onClick={() => window.closeCustomConfirm?.(false)} style={{ minWidth: 100 }}>Cancel</button>
            <button className="btn-primary" onClick={() => window.closeCustomConfirm?.(true)} style={{ minWidth: 100 }}>Confirm</button>
          </div>
        </div>
      </div>
    </>
  );
}
